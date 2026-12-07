# EQ reference and listening profiles (0.1.17)

## Reference basis

- [AutoEq methodology](https://github.com/jaakkopasanen/AutoEq/wiki/How-Does-AutoEq-Work%3F): headphone correction is measured response minus a target (e.g. Harman), not a universal genre EQ.
- [miniDSP target curves](https://docs.minidsp.com/product-manuals/ears-pro/technical/target-curves.html): explains headphone measurement and target compensation.
- [VLC octave-band reference](https://fossies.org/dox/vlc-3.0.23/equalizer__presets_8h.html): ISO-like 10-band layout, established music preset categories; different filter/preamp implementation.
- [RTINGS EQ methodology](https://www.rtings.com/headphones/learn/how-to-eq-your-headphones): measurement-based and subjective tuning are distinct.

The following curves are independent DGX listening proposals, inspired by established octave-band EQ practice, not copies of VLC coefficients, Harman calibration, or scientifically validated genre standards. The exact headphone model and reliable measured response are needed for a true reference correction. Neutre is electrical flat/bypass, not proof of acoustically neutral headphones.

| Profile | 31.5 | 63 | 125 | 250 | 500 | 1k | 2k | 4k | 8k | 16k |
|---|---|---|---|---|---|---|---|---|---|---|
| Neutre | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| Rock | 5 | 4 | 0 | -4 | -3 | 1 | 4 | 6 | 5 | 3 |
| Jazz | 4 | 4 | 1 | -3 | -2 | 1 | 3 | 4 | 2 | 1 |
| Techno | 7 | 6 | 2 | -3 | -4 | -1 | 2 | 4 | 5 | 3 |
| Rap / Hip-hop | 7 | 6 | 3 | -2 | -3 | 0 | 3 | 3 | 1 | 0 |
| Drum and Bass | 8 | 6 | 1 | -3 | -4 | -2 | 2 | 5 | 4 | 2 |
| Pop | -2 | 1 | 3 | 4 | 3 | 0 | -1 | -2 | -1 | -2 |
| Classique | 0 | 0 | 0 | 0 | 0 | -1 | -3 | -4 | -4 | -5 |
| Voix | -6 | -5 | -3 | -1 | 2 | 4 | 5 | 4 | 1 | -2 |
| Jeux | -4 | -3 | -2 | -2 | 0 | 2 | 5 | 6 | 3 | 0 |
| Basses profondes | 8 | 7 | 3 | 0 | -2 | -2 | -1 | 0 | 0 | 0 |
| Acoustique | 1 | 2 | 2 | -2 | -1 | 1 | 3 | 4 | 2 | 0 |
| Douceur | 2 | 2 | 1 | 0 | 0 | -1 | -3 | -5 | -5 | -4 |
| Écoute en V | 6 | 5 | 1 | -4 | -5 | -2 | 2 | 5 | 6 | 4 |

## Automatic headroom

Live EQ uses the actual 48 kHz, Q=1.4 peaking biquads. The bank precomputes each filter's maximum dB response over 64 intervals before graph processing. Peaking magnitudes are monotonic away from the center; interval endpoints and the center bound each band. On settings changes sum the ten interval bounds, take the largest, add 0.5 dB and round up; use a precomputed scalar table. All-cut or neutral settings need zero EQ compensation. The existing user makeup gain is still separate; adding it back reduces protection and may invoke the limiter. This is a conservative steady-state frequency response bound, not a guarantee of no transient or intersample overshoot. No lookahead buffering or audio-thread trigonometry. The limiter remains a fallback. Negative preamp reduces available output voltage; it cannot solve Exciter.

Physical listening, gain staging and distortion are still pending. Do not equate preset gains with a measured acoustic response.
