"""Repeatable streaming benchmark runner for sherpa-onnx model packs."""
import argparse
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_BIN = ROOT / "target/release/transcribe_fixture.exe" if sys.platform == "win32" else ROOT / "target/release/transcribe_fixture"
DEFAULT_MODELS = ROOT / "target/test-fixtures/sherpa/models"
DEFAULT_INFERENCE = ROOT / "target/test-fixtures/inference"


def run_case(
    binary: Path,
    label: str,
    model: Path,
    audio: Path,
    *,
    chunk_ms: int = 160,
    prime_ms: int = 160,
    threads: int = 4,
    provider: str = "cpu",
    max_segment_s: int = 30,
    expected: Path | None = None,
) -> dict:
    cmd = [
        str(binary),
        "--model",
        str(model),
        "--audio",
        str(audio),
        "--chunk-ms",
        str(chunk_ms),
        "--prime-silence-ms",
        str(prime_ms),
        "--threads",
        str(threads),
        "--provider",
        provider,
        "--max-segment-s",
        str(max_segment_s),
    ]
    if expected:
        cmd += ["--expected", str(expected)]
    proc = subprocess.run(cmd, capture_output=True, text=True)
    if proc.returncode != 0 and not proc.stdout.strip():
        return {"label": label, "error": proc.stderr.strip(), "returncode": proc.returncode}
    data = json.loads(proc.stdout)
    data["label"] = label
    data["returncode"] = proc.returncode
    return data


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=DEFAULT_BIN)
    parser.add_argument("--models-dir", type=Path, default=DEFAULT_MODELS)
    parser.add_argument("--inference-dir", type=Path, default=DEFAULT_INFERENCE)
    parser.add_argument("--clips-dir", type=Path, default=None, help="Optional directory of extra WAV clips (e.g. HasanAbi D1032-D1038)")
    parser.add_argument("--output", type=Path, default=ROOT / "target/test-results/sherpa-benchmark.json")
    args = parser.parse_args()

    if not args.binary.is_file():
        print(f"Missing benchmark binary: {args.binary}. Build with: cargo build --locked --release -p scrybe_core --features asr-runtime --bin transcribe_fixture", file=sys.stderr)
        return 1

    nem_160 = args.models_dir / "sherpa-onnx-nemotron-speech-streaming-en-0.6b-160ms-int8-2026-04-25"
    nem_80 = args.models_dir / "sherpa-onnx-nemotron-speech-streaming-en-0.6b-80ms-int8-2026-04-25"
    ru_zip = args.models_dir / "sherpa-onnx-streaming-zipformer-small-ru-vosk-int8-2025-08-16"
    ru_tone = args.models_dir / "sherpa-onnx-streaming-t-one-russian-2025-09-08"

    results: list[dict] = []

    for pack_name, pack, chunk in [("nemotron-80ms", nem_80, 80), ("nemotron-160ms", nem_160, 160)]:
        if not pack.is_dir():
            continue
        for prime in (0, 160, 240, 320):
            r = run_case(
                args.binary,
                f"{pack_name}:basic_en_short:prime={prime}",
                pack,
                ROOT / "fixtures/transcription/basic_en_short.wav",
                chunk_ms=chunk,
                prime_ms=prime,
                expected=ROOT / "fixtures/transcription/basic_en_short.expected.json",
            )
            results.append(r)
            print(f"[prime] {r['label']} -> text={r.get('text')!r} rtf={r.get('rtf', 0):.3f} p95={r.get('p95_step_ms', 0):.1f}ms ttft={r.get('ttft_audio_ms')}ms rev={r.get('backward_revisions')} drastic={r.get('drastic_revisions')}")

        for clip in ("silence", "hum_and_room_noise", "steady_tone", "click_bursts", "speech_with_ambient_tail", "dima_clip"):
            wav = args.inference_dir / f"{clip}.wav"
            if not wav.is_file():
                continue
            r = run_case(args.binary, f"{pack_name}:noise/{clip}", pack, wav, chunk_ms=chunk, prime_ms=160)
            results.append(r)
            print(f"[noise] {r['label']} -> text={r.get('text')!r} rtf={r.get('rtf', 0):.3f} pause={r.get('pause_rollovers')} sent={r.get('sentence_rollovers')}")

        if args.clips_dir and args.clips_dir.is_dir():
            for wav in sorted(args.clips_dir.glob("*.wav")):
                r = run_case(args.binary, f"{pack_name}:clip/{wav.stem}", pack, wav, chunk_ms=chunk, prime_ms=160)
                results.append(r)
                print(f"[clip]  {r['label']} -> rtf={r.get('rtf', 0):.3f} p95={r.get('p95_step_ms', 0):.1f}ms rev/min={r.get('backward_revisions_per_min', 0):.1f} drastic={r.get('drastic_revisions')}")

    if ru_zip.is_dir():
        for wav_name in ("0.wav", "1.wav"):
            wav = ru_zip / "test_wavs" / wav_name
            if wav.is_file():
                r = run_case(args.binary, f"ru-zipformer-vosk:{wav_name}", ru_zip, wav)
                results.append(r)
                print(f"[ru]    {r['label']} -> text={r.get('text')!r} rtf={r.get('rtf', 0):.3f} p95={r.get('p95_step_ms', 0):.1f}ms")

    if ru_tone.is_dir() and (ru_tone / "0.wav").is_file():
        r = run_case(args.binary, "ru-t-one-ctc:0.wav", ru_tone, ru_tone / "0.wav")
        results.append(r)
        print(f"[ru]    {r['label']} -> text={r.get('text')!r} rtf={r.get('rtf', 0):.3f} p95={r.get('p95_step_ms', 0):.1f}ms")

    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(results, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(f"Wrote {len(results)} results to {args.output}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
