"""Experimental offline conversion of a 48 kHz DGX HRIR bank to 96 kHz.

This is NOT a profile accepted by the current APO. All kernels retain a
common causal delay of 32 samples (1/3 ms); no independent ear normalization.
Only the existing measured frequency band can be reconstructed.
"""
import argparse
from pathlib import Path

import numpy as np

INPUT_TAPS = 512
OUTPUT_TAPS = 1152
DELAY = 32


def convert(raw):
    """Convert 16 little-endian f64 kernels, preserving transfer-function gain."""
    if len(raw) != 16 * INPUT_TAPS * 8:
        raise ValueError("expected exactly 16 x 512 float64 coefficients")
    h = np.frombuffer(raw, dtype="<f8").reshape(16, INPUT_TAPS)
    if not np.isfinite(h).all() or np.max(np.abs(h)) > 8 or not np.any(h):
        raise ValueError("invalid or empty HRIR bank")
    # Zero-stuff, then use a causal unity-DC half-band low-pass. A filter
    # impulse response (unlike resampled audio) must preserve its DC gain.
    n = np.arange(-DELAY, DELAY + 1, dtype=np.float64)
    fir = 0.5 * np.sinc(n / 2) * np.kaiser(n.size, 8.6)
    fir /= fir.sum()
    result = np.zeros((16, OUTPUT_TAPS), dtype="<f8")
    for i, kernel in enumerate(h):
        stuffed = np.zeros(2 * INPUT_TAPS - 1)
        stuffed[::2] = kernel
        response = np.convolve(stuffed, fir)
        # Preserve the entire interpolator tail, including a nonzero last tap.
        result[i, : response.size] = response
    return result


def self_test():
    h = np.zeros((16, INPUT_TAPS), dtype="<f8")
    h[0, 10] = 0.5
    h[1, 17] = -0.25
    h[2, -1] = 0.75
    h[6:8, 0] = 0.5  # Equal-ear LFE.
    y = convert(h.tobytes())
    np.testing.assert_allclose(y.sum(axis=1), h.sum(axis=1), atol=1e-12)
    assert np.argmax(abs(y[0])) == 2 * 10 + DELAY
    assert np.argmax(abs(y[1])) == 2 * 17 + DELAY
    assert np.argmax(abs(y[2])) == 2 * 511 + DELAY
    assert np.count_nonzero(y[2, 1024:]) > 0
    assert np.array_equal(y[6], y[7]) and not np.any(y[3:6])
    # Compare complex response after removing only the known common delay.
    for hz in (100, 1000, 10000, 18000):
        x = h @ np.exp(-2j * np.pi * hz * np.arange(INPUT_TAPS) / 48000)
        z = y @ np.exp(-2j * np.pi * hz * np.arange(OUTPUT_TAPS) / 96000)
        z *= np.exp(2j * np.pi * hz * DELAY / 96000)
        np.testing.assert_allclose(z, x, atol=0.002, rtol=0.002)
    stop = y[0] @ np.exp(-2j * np.pi * 30000 * np.arange(OUTPUT_TAPS) / 96000)
    assert abs(stop) < 0.0002
    for bad in (b"", bytes(h.nbytes), np.full(h.shape, np.nan, dtype="<f8").tobytes()):
        try:
            convert(bad)
        except ValueError:
            pass
        else:
            raise AssertionError("invalid input accepted")
    print("96 kHz offline HRIR tests passed (synthetic bank; no hardware claim)")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", nargs="?", type=Path)
    parser.add_argument("output", nargs="?", type=Path)
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        self_test()
        return
    if args.source is None or args.output is None:
        parser.error("source and output are required")
    result = convert(args.source.read_bytes())
    with args.output.open("xb") as f:
        f.write(result.tobytes())
    print(f"96 kHz experimental bank: {OUTPUT_TAPS} taps, {DELAY} samples common delay")


if __name__ == "__main__":
    main()
