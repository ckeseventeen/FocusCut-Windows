#!/usr/bin/env bash
# FocusCut-Windows Phase 1 verification (Linux / macOS)
set -euo pipefail
cd "$(dirname "$0")/.."

TMP_DIR="$(mktemp -d)"
cleanup() { rm -rf "$TMP_DIR"; }
trap cleanup EXIT

echo "==> 1/6 Cargo clippy & unit/integration tests"
cargo clippy --all-targets -- -D warnings
cargo test

echo "==> 2/6 Build focuscut-cli (release)"
cargo build --release -p focuscut-cli
CLI=(./target/release/focuscut-cli)

echo "==> 3/6 CLI 18-subcommand contract checks"
HELP="$("${CLI[@]}" --help)"
for cmd in make-sample inspect validate measure-sync measure-cuts transcribe rough-cut export context plan audit subtitles chapters idle frame storyboard cut-preview declare-click; do
  if ! grep -q -- "$cmd" <<<"$HELP"; then
    echo "FAIL: missing subcommand '$cmd'" >&2
    exit 1
  fi
done
echo "ok: all 18 subcommands listed"

# Missing API key must fail cleanly in online rough-cut mode
set +e
"${CLI[@]}" rough-cut --project "$TMP_DIR" --account __focuscut_missing_key__ >/dev/null 2>&1
rc=$?
set -e
if [ "$rc" -eq 0 ]; then
  echo "FAIL: online rough-cut succeeded without API key" >&2
  exit 1
fi
echo "ok: online rough-cut fails cleanly when API key is absent (exit $rc)"

echo "==> 4/6 Full synthetic sample pipeline, exports & read-only media/ SHA-256"
P="$TMP_DIR/sample.focuscut"
"${CLI[@]}" make-sample --out "$P" >/dev/null
HASH_BEFORE="$(find "$P/media" -type f | sort | xargs sha256sum)"

"${CLI[@]}" inspect --project "$P" | python3 -m json.tool >/dev/null
"${CLI[@]}" validate --project "$P" | python3 -m json.tool >/dev/null
"${CLI[@]}" measure-sync --project "$P" | python3 -m json.tool >/dev/null
"${CLI[@]}" measure-cuts --project "$P" | python3 -m json.tool >/dev/null
"${CLI[@]}" transcribe --project "$P" --engine silence | python3 -m json.tool >/dev/null
"${CLI[@]}" context --project "$P" | python3 -m json.tool >/dev/null
"${CLI[@]}" audit --project "$P" | python3 -m json.tool >/dev/null
"${CLI[@]}" subtitles --project "$P" --clean --srt --out "$P/derived/test.srt" >/dev/null
"${CLI[@]}" chapters --project "$P" --format youtube >/dev/null
"${CLI[@]}" idle --project "$P" | python3 -m json.tool >/dev/null
"${CLI[@]}" frame --project "$P" --source-ms 1000 --ocr --out "$P/derived/f.png" | python3 -m json.tool >/dev/null
"${CLI[@]}" storyboard --project "$P" --from-ms 0 --to-ms 6000 --every-ms 2000 --out "$P/derived/sb.png" | python3 -m json.tool >/dev/null
"${CLI[@]}" cut-preview --project "$P" --cut-index 0 --out "$P/derived/seam.wav" | python3 -m json.tool >/dev/null
"${CLI[@]}" declare-click --project "$P" --t-ms 15000 --x 0.5 --y 0.5 --recluster | python3 -m json.tool >/dev/null

# Verify bare-filename output works from arbitrary CWD
ABS_CLI="$(pwd)/target/release/focuscut-cli"
(cd "$TMP_DIR" && "$ABS_CLI" export --project "$P" --format srt --out bare_out.srt >/dev/null)
test -s "$TMP_DIR/bare_out.srt"

# Shorten copy duration for fast MP4/GIF export verification
P_EXP="$TMP_DIR/export.focuscut"
"${CLI[@]}" make-sample --out "$P_EXP" >/dev/null
"${CLI[@]}" export --project "$P_EXP" --format fcpxml --out "$P_EXP/derived/out.fcpxml" --measure | python3 -m json.tool >/dev/null
"${CLI[@]}" export --project "$P_EXP" --format srt --out "$P_EXP/derived/out.srt" --measure | python3 -m json.tool >/dev/null
"${CLI[@]}" export --project "$P_EXP" --format gif --out "$P_EXP/derived/out.gif" --measure | python3 -m json.tool >/dev/null
"${CLI[@]}" export --project "$P_EXP" --format mp4 --preset 1080p --normalize-loudness --out "$P_EXP/derived/out.mp4" --measure | python3 -m json.tool >/dev/null

test -s "$P/derived/f.png"
test -s "$P/derived/sb.png"
test -s "$P/derived/seam.wav"
test -s "$P_EXP/derived/out.fcpxml"
test -s "$P_EXP/derived/out.srt"
test -s "$P_EXP/derived/out.gif"
test -s "$P_EXP/derived/out.mp4"

STREAMS="$(ffprobe -v error -show_entries stream=codec_type -of default=noprint_wrappers=1:nokey=1 "$P_EXP/derived/out.mp4")"
grep -qx "video" <<<"$STREAMS"
grep -qx "audio" <<<"$STREAMS"
echo "ok: exported MP4 contains both video and audio streams"

HASH_AFTER="$(find "$P/media" -type f | sort | xargs sha256sum)"
test "$HASH_BEFORE" = "$HASH_AFTER"
echo "ok: media/ SHA-256 unchanged after full pipeline"

# Tampered expected.json must make measure-sync fail
python3 - "$P/expected.json" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
d["startOffsetsUs"]["t_ios"] = 999999
json.dump(d, open(sys.argv[1], "w"), indent=2)
PY
set +e
"${CLI[@]}" measure-sync --project "$P" >/dev/null 2>&1
tcode=$?
set -e
test "$tcode" -ne 0
echo "ok: tampered expected.json rejected (exit $tcode)"

# Invalid EDL must be rejected without mutating timeline.json
python3 - "$P/data/timeline.json" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
d["segments"][0]["sourceEndUs"] = 99999999
json.dump(d, open(sys.argv[1], "w"), indent=2)
PY
TL_BEFORE="$(sha256sum "$P/data/timeline.json" | awk '{print $1}')"
set +e
"${CLI[@]}" validate --project "$P" >/dev/null 2>&1
vcode=$?
set -e
TL_AFTER="$(sha256sum "$P/data/timeline.json" | awk '{print $1}')"
test "$vcode" -ne 0
test "$TL_BEFORE" = "$TL_AFTER"
echo "ok: invalid EDL rejected without mutating file (exit $vcode)"

echo "==> 5/5 Frontend typecheck, unit tests, and production build"
(
  cd frontend
  if [ -d node_modules ]; then
    npm run typecheck
    npm test
    npm run build
  else
    npm install --no-audit --no-fund
    npm run typecheck
    npm test
    npm run build
  fi
)

echo "==> 6/6 Source file size hygiene check (<= 400 lines)"
LONG_FILES="$(find crates src-tauri frontend/src -type f \( -name '*.rs' -o -name '*.ts' -o -name '*.tsx' \) -print0 \
  | xargs -0 wc -l | awk '$2 != "total" && $1 > 400 {print $1, $2}')"
if [ -n "$LONG_FILES" ]; then
  echo "$LONG_FILES" >&2
  echo "FAIL: source files exceed 400 lines" >&2
  exit 1
fi
echo "ok: all source files <= 400 lines"

echo "ALL CHECKS PASSED"
