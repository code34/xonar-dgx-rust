"""Generate deterministic channel-identification WAVs using the real Rust renderer."""
import argparse
import subprocess
import tempfile
import wave
from pathlib import Path
import numpy as np

RATE = 48000
SLOT = 2 * RATE
NAMES = ["FL", "FR", "FC", "LFE", "BL", "BR", "SL", "SR"]

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("renderer", type=Path)
    parser.add_argument("profiles", type=Path)
    args = parser.parse_args()
    renderer = args.renderer.resolve()
    folder = args.profiles.resolve()
    rng = np.random.default_rng(42)
    # Identical broadband excitation for every directional channel.
    n = RATE
    t = np.arange(n) / RATE
    noise = rng.normal(size=n)
    spectrum = np.fft.rfft(noise)
    freq = np.fft.rfftfreq(n, 1 / RATE)
    spectrum *= np.where((freq >= 120) & (freq <= 14000),
                         1 / np.sqrt(np.maximum(freq, 120)), 0)
    signal = np.fft.irfft(spectrum, n=n)
    signal *= 0.5 / np.max(np.abs(signal))
    fade = np.ones(n)
    fade[:2400] = np.linspace(0, 1, 2400)
    fade[-2400:] = np.linspace(1, 0, 2400)
    signal *= fade
    for channels, layout in [(6, "5.1"), (8, "7.1")]:
        pcm = np.zeros((channels * SLOT, 8), dtype="<f4")
        for ch in range(channels):
            pcm[ch*SLOT:ch*SLOT+n, ch] = (
                0.3*np.sin(2*np.pi*60*t)*fade if ch == 3 else signal
            )
        rendered = {}
        with tempfile.TemporaryDirectory() as temp:
            inp = Path(temp) / "input.raw"
            pcm.tofile(inp)
            for profile in ("D1", "D2"):
                out = Path(temp) / f"{profile}.raw"
                result = subprocess.run(
                    [str(renderer), str(channels), str(folder / f"{profile}-{layout}.raw"),
                     str(inp), str(out)], capture_output=True, text=True, check=True
                )
                print(result.stdout.strip())
                if "overloads: 0" not in result.stdout:
                    raise RuntimeError("Renderer reported overloads")
                data = np.fromfile(out, dtype="<f4").astype(np.float64).reshape(-1, 2)
                if data.shape != (len(pcm), 2) or not np.isfinite(data).all():
                    raise ValueError("Invalid rendered output")
                for ch in range(channels):
                    if np.max(np.abs(data[ch*SLOT:(ch+1)*SLOT])) < 1e-8:
                        raise ValueError(f"Silent channel {NAMES[ch]}")
                rendered[profile] = data
        # Match overall RMS, excluding LFE, with one constant gain per file.
        # Never normalize ears or individual directions independently.
        rms = {}
        for profile, data in rendered.items():
            directional = np.concatenate([data[ch*SLOT:(ch+1)*SLOT]
                                          for ch in range(channels) if ch != 3])
            rms[profile] = float(np.sqrt(np.mean(directional**2)))
        target = min(0.06, *(0.5*rms[p]/np.max(np.abs(d)) for p, d in rendered.items()))
        for profile, data in rendered.items():
            gain = target / rms[profile]
            data *= gain
            if np.max(np.abs(data)) > 0.500001:
                raise ValueError("Peak safety check failed")
            with wave.open(str(folder / f"listen-{profile}-{layout}.wav"), "wb") as w:
                w.setnchannels(2)
                w.setsampwidth(2)
                w.setframerate(RATE)
                w.writeframes(np.rint(data * 32767).astype("<i2").tobytes())
            print(f"{profile} {layout}: matched RMS {target:.6f}, gain {gain:.6f}")
    (folder / "LISTEN.txt").write_text(
        "Use headphones, start at low volume, disable existing virtual surround and EQ.\n"
        "Each slot starts at 0, 2, 4, 6, 8, 10, 12, 14 seconds.\n"
        "Order: front left, front right, center, LFE, rear left, rear right, side left, side right.\n"
        "5.1 uses the first six slots only. Compare D1 and D2 of the same layout.\n"
        "These are localization tests, not music fidelity or end-to-end latency tests.\n",
        encoding="utf-8"
    )

if __name__ == "__main__":
    main()
