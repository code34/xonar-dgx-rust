"""Build the offline, blind HRTF listening test using the real Rust renderer."""
import argparse
import base64
import io
import json
from pathlib import Path
import subprocess
import tempfile
import wave
import numpy as np

RATE = 48000
SLOT = 38400
PROFILES = ("D1", "D2", "H3", "H4")
POSITIONS = (0, 1, 2, 4, 5, 6, 7)


def build(renderer, profiles, seed):
    rng = np.random.default_rng(seed)
    n = 29000
    freq = np.fft.rfftfreq(n, 1 / RATE)
    spectrum = np.fft.rfft(rng.standard_normal(n))
    spectrum *= np.where((freq >= 180) & (freq <= 14000),
                         1 / np.sqrt(np.maximum(freq, 180)), 0)
    pulse = np.fft.irfft(spectrum, n=n)
    fade = 960
    window = np.sin(np.linspace(0, np.pi / 2, fade)) ** 2
    pulse[:fade] *= window
    pulse[-fade:] *= window[::-1]
    pulse *= 0.18 / np.max(np.abs(pulse))
    samples = np.zeros((len(POSITIONS) * SLOT, 8), dtype="<f4")
    for step, channel in enumerate(POSITIONS):
        samples[step * SLOT + 2400:step * SLOT + 2400 + n, channel] = pulse

    rendered = {}
    with tempfile.TemporaryDirectory() as temp:
        temp = Path(temp)
        src = temp / "input.raw"
        samples.tofile(src)
        for profile in PROFILES:
            dst = temp / (profile + ".raw")
            argv = [str(renderer), "8", str(profiles / f"{profile}-71.raw"), str(src), str(dst)]
            result = subprocess.run(argv, capture_output=True, text=True, check=True)
            if "overloads: 0" not in result.stdout:
                raise RuntimeError(result.stdout)
            out = np.fromfile(dst, dtype="<f4").astype("f8").reshape(-1, 2)
            if out.shape != (len(samples), 2) or not np.isfinite(out).all():
                raise RuntimeError(f"Invalid offline renderer output: {profile}")
            for step, channel in enumerate(POSITIONS):
                rendered[(profile, channel)] = out[step*SLOT:(step+1)*SLOT]
    rms = {k: np.sqrt(np.mean(v**2)) for k, v in rendered.items()}
    if min(rms.values()) < 1e-8:
        raise RuntimeError("Silent trial")
    # Match all trials with a single scalar per stereo clip, never per ear.
    # Limit peaks by lowering the shared target, not by clipping or compression.
    target = min(0.035, *(0.22 * rms[k] / np.max(np.abs(v)) for k, v in rendered.items()))
    trials = []
    for (profile, channel), v in rendered.items():
        data = np.rint(v * (target / rms[(profile, channel)]) * 32767).astype("<i2")
        actual = np.sqrt(np.mean((data.astype("f8") / 32767)**2))
        if abs(actual / target - 1) > 0.001 or np.max(np.abs(data)) > 7210:
            raise RuntimeError("Level or peak mismatch")
        with io.BytesIO() as raw:
            with wave.open(raw, "wb") as w:
                w.setparams((2, 2, RATE, SLOT, "NONE", "not compressed"))
                w.writeframes(data.tobytes())
            encoded = base64.b64encode(raw.getvalue()).decode("ascii")
        trials.append({"profile": profile, "position": channel, "wav": encoded})
    return trials, target


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("renderer", type=Path)
    parser.add_argument("profiles", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--seed", type=int, default=20261209)
    args = parser.parse_args()
    trials, level = build(args.renderer.resolve(), args.profiles.resolve(), args.seed)
    template = (Path(__file__).parent / "hrtf_test_template.html").read_text(encoding="utf-8")
    if template.count("__DGX_TRIALS__") != 1:
        raise RuntimeError("Invalid guide template")
    # Input JSON contains only closed profile names, integers, base64.
    html = template.replace("__DGX_TRIALS__", json.dumps(trials, separators=(",", ":")))
    with args.output.open("x", encoding="utf-8") as file:
        file.write(html)
    print(f"{len(trials)} clips, common stereo RMS {20*np.log10(level):.2f} dBFS, peak <= -13 dBFS")


if __name__ == "__main__":
    main()
