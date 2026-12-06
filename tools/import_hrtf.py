"""Convert measured SimpleFreeFieldHRIR SOFA data to Rust FIR arrays.
Requires numpy and h5py. No resampling or independent ear normalization.
"""
import argparse
import hashlib
from pathlib import Path
import h5py
import numpy as np

def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("sofa", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("--layout", choices=["5.1", "7.1"], required=True)
    p.add_argument("--rate", type=int, default=48000)
    p.add_argument("--raw", action="store_true", help="Export 512-tap little-endian f64 for render_pcm")
    args = p.parse_args()
    angles = [30, -30, 0, None, 110, -110] if args.layout == "5.1" else [30, -30, 0, None, 150, -150, 90, -90]
    with h5py.File(args.sofa, "r") as f:
        def attr(obj, name):
            value = obj.attrs[name]
            return value.decode() if isinstance(value, bytes) else str(value)
        if attr(f, "SOFAConventions") != "SimpleFreeFieldHRIR":
            raise ValueError("Unsupported SOFA convention")
        pos = f["SourcePosition"]
        if attr(pos, "Type") != "spherical" or "degree" not in attr(pos, "Units"):
            raise ValueError("Expected spherical positions in degrees")
        xyz = np.asarray(pos)
        for key in ("ListenerPosition", "ListenerView", "ListenerUp", "ReceiverPosition"):
            if key not in f:
                raise ValueError(f"Missing geometry field {key}")
            value = np.asarray(f[key])
            print(f"{key}: shape={value.shape}, first values={value.ravel()[:12].tolist()}")
        ir = np.asarray(f["Data.IR"], dtype=np.float64)
        rate = np.asarray(f["Data.SamplingRate"])
        delay = np.asarray(f["Data.Delay"])
        if not np.all(rate == args.rate) or not np.all(delay == 0):
            raise ValueError("Rate mismatch or external delays: refusing lossy conversion")
        if ir.ndim != 3 or ir.shape[1] != 2 or not 1 <= ir.shape[2] <= 512 or xyz.shape != (ir.shape[0], 3):
            raise ValueError("Unsupported measurement dimensions")
        if not np.isfinite(ir).all() or not np.isfinite(xyz).all() or np.max(np.abs(ir)) > 8:
            raise ValueError("Invalid coefficients or coordinates")
        taps = ir.shape[2]
        kernels = np.zeros((8, 2, taps))
        selected = []
        for ch, az in enumerate(angles):
            if az is None:
                # Route the already band-limited LFE equally to both ears.
                # Unity total amplitude, without an assumed cinema +10 dB boost.
                kernels[ch, :, 0] = 0.5
                continue
            delta = (xyz[:, 0] - az + 180) % 360 - 180
            error = np.hypot(delta, xyz[:, 1])
            i = int(np.argmin(error))
            if error[i] > 5:
                raise ValueError(f"No measurement within five degrees of {az}")
            kernels[ch] = ir[i]
            selected.append((ch, xyz[i].tolist()))
        # Cross-check physical left/right orientation, independently of labels.
        # Wide-angle sources must deliver more broadband energy to the near ear.
        left, right = (4, 5) if args.layout == "5.1" else (6, 7)
        energy = np.sum(kernels**2, axis=2)
        if not (energy[left, 0] > energy[left, 1] and energy[right, 1] > energy[right, 0]):
            raise ValueError("Measured interaural energy contradicts channel mapping")
        print(f"Selected {args.layout}: {selected}; lateral energies {energy[[left, right]].tolist()}")
    if args.raw:
        if args.rate != 48000 or taps > 512:
            raise ValueError("Offline renderer requires 48 kHz and at most 512 taps; no truncation")
        padded = np.zeros((8, 2, 512), dtype="<f8")
        padded[:, :, :taps] = kernels
        with args.output.open("xb") as out:
            out.write(padded.tobytes())
        return
    def rust_array(a):
        if a.ndim == 1:
            return "[" + ", ".join(format(float(x), ".17e") for x in a) + "]"
        return "[" + ",\n".join(rust_array(x) for x in a) + "]"
    digest = hashlib.sha256(args.sofa.read_bytes()).hexdigest()
    args.output.write_text(
        f"// Source SHA256: {digest}\n// Layout: {args.layout}; rate: {args.rate}\n"
        f"// Selected positions: {selected}\n// LFE: equal-ear mix, assumes band-limited input; no +10 dB boost.\n"
        f"pub const HRTF: [[[f64; {taps}]; 2]; 8] = {rust_array(kernels)};\n",
        encoding="utf-8",
    )

if __name__ == "__main__":
    main()
