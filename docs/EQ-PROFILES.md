# EQ reference and listening profiles (0.1.26)

## Reference basis

- [AutoEq methodology](https://github.com/jaakkopasanen/AutoEq/wiki/How-Does-AutoEq-Work%3F): headphone correction is measured response minus a target (e.g. Harman), not a universal genre EQ.
- [miniDSP target curves](https://docs.minidsp.com/product-manuals/ears-pro/technical/target-curves.html): explains headphone measurement and target compensation.
- [VLC octave-band reference](https://fossies.org/dox/vlc-3.0.23/equalizer__presets_8h.html): ISO-like 10-band layout, established music preset categories; different filter/preamp implementation.
- [RTINGS EQ methodology](https://www.rtings.com/headphones/learn/how-to-eq-your-headphones): measurement-based and subjective tuning are distinct.

The following curves are independent DGX listening proposals, inspired by established octave-band EQ practice, not copies of VLC coefficients, Harman calibration, or scientifically validated genre standards. The exact headphone model and reliable measured response are needed for a true reference correction. Neutre is electrical flat/bypass, not proof of acoustically neutral headphones.

| Profile | 31.5 | 63 | 125 | 250 | 500 | 1k | 2k | 4k | 8k | 16k |
|---|---|---|---|---|---|---|---|---|---|---|
| Neutre | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| Précision | 0 | 0 | -1 | -2 | -1 | 0 | 1 | 2 | 1 | 0 |
| Naturel | 1 | 1 | 0 | -1 | 0 | 0 | 0 | 1 | 0 | 0 |
| Rock | 2 | 2 | 0 | -1 | -1 | 0 | 1 | 2 | 1 | 0 |
| Jazz | 1 | 2 | 1 | 0 | -1 | 0 | 1 | 1 | 0 | 0 |
| Techno | 3 | 2 | 1 | -1 | -2 | -1 | 0 | 1 | 1 | 0 |
| Rap / Hip-hop | 3 | 2 | 1 | -1 | -1 | 0 | 1 | 1 | 0 | 0 |
| Drum and Bass | 4 | 3 | 0 | -2 | -1 | 0 | 1 | 2 | 1 | 0 |
| Pop | 0 | 1 | 0 | 0 | -1 | 0 | 1 | 2 | 1 | 0 |
| Classique | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 |
| Voix | -3 | -2 | -1 | -1 | 0 | 1 | 2 | 2 | 0 | -1 |
| Jeux | -2 | -1 | -1 | -1 | 0 | 1 | 2 | 2 | 1 | 0 |
| Basses profondes | 4 | 3 | 1 | 0 | -1 | 0 | 0 | 0 | 0 | 0 |
| Acoustique | 0 | 1 | 0 | -1 | -1 | 0 | 1 | 2 | 1 | 0 |
| Douceur | 1 | 1 | 0 | 0 | 0 | 0 | -1 | -2 | -2 | -1 |
| Écoute en V | 3 | 2 | 0 | -1 | -2 | -1 | 0 | 1 | 2 | 1 |

The 0.1.26 presets use at most +4 dB per band, with milder neighboring-band overlap. Precision and Natural are optional listening starting points. Existing saved custom curves are not overwritten. The UI displays input peak and the maximum configured automatic EQ headroom among active streams, alongside output peak and limiter reduction. No claimed headphone-specific calibration.

## Automatic headroom

Live EQ uses rate-matched 48/96 kHz, Q=1.4 peaking biquads. The bank precomputes each filter's maximum dB response over 64 intervals before graph processing. Peaking magnitudes are monotonic away from the center; interval endpoints and the center bound each band. On settings changes sum the ten interval bounds, take the largest, add 0.5 dB and round up; use a precomputed scalar table. All-cut or neutral settings need zero EQ compensation. The 16 modern curves are retained; legacy 0.1.25 duplicates are removed. With the limiter enabled, fixed EQ attenuation is zero: quiet and out-of-band signals keep the selected makeup gain, and the existing linked peak limiter acts on actual overshoots. With the limiter disabled, retain the conservative fixed bound. This is not a loudness normalization algorithm; the intended tonal cuts and actual peak limiting may still change perceived level. This is a conservative steady-state frequency response bound, not a guarantee of no transient or intersample overshoot. No lookahead buffering or audio-thread trigonometry. The limiter remains a fallback. Negative preamp reduces available output voltage; it cannot solve Exciter.

Physical listening, gain staging and distortion are still pending. Do not equate preset gains with a measured acoustic response.

## Casque and room follow-up

48 kHz / 24-bit is the recommended starting format; 96 kHz remains optional. The derived 96 kHz filters add no measured acoustic detail. Headphone correction and room depth are preallocated and ramped on the audio owner. The two DSP buttons publish the displayed DSP settings, never codec registers. Confirmation requires a processed block with matching gain/EQ, scene, correction and depth. Direct explicitly bypasses tone and room DSP. The model-specific correction is only for the wired Cloud Alpha; other models are not calibrated. Revised room energy is ordered small/medium/large for centered, lateral and single-channel impulses, in both precision states and the balanced/wide character; perceived room size must still be checked in listening tests.
