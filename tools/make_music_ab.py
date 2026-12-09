"""Render quiet, level-matched original diagnostic music loops via the live APO core."""
import argparse
import hashlib
import json
from pathlib import Path
import random
import subprocess
import tempfile
import wave
import numpy as np

RATE = 48000
VARIANTS = ((3, 0, 1, "grande pièce d'origine"), (3, 1, 1, "directionnelle discrète"),
            (3, 2, 1, "directionnelle renforcée"))


def loop(style):
    tempo = 94 if style == "Glisse" else 86
    beat = 60 / tempo
    duration = int(16 * beat * RATE)
    t = np.arange(duration) / RATE
    rng = np.random.default_rng(42 if style == "Glisse" else 16)
    mid, side = np.zeros(duration), np.zeros(duration)

    def put(dst, offset, length, func):
        start = int(offset * RATE)
        stop = min(start + int(length * RATE), duration)
        if stop > start:
            dst[start:stop] += func(np.arange(stop-start) / RATE)

    for i in range(16):
        for pos in ([0., .62] if i % 4 == 2 else [0.] if i % 4 == 0 else []):
            put(mid, (i+pos)*beat, .16, lambda x: .20 * np.sin(
                2*np.pi*(44*x+2.2*(1-np.exp(-x/.027))))*np.exp(-x/.038)*np.minimum(1,x/.003))
        if i % 4 in (1, 3):
            put(mid, i*beat, .16, lambda x: (.09*rng.standard_normal(len(x)) +
                .035*np.sin(2*np.pi*182*x))*np.exp(-x/.031)*np.minimum(1,x/.002))
        frequency = (49, 55, 62, 46)[i//4]
        if style == "Glisse":
            f = frequency + 9*np.exp(-np.mod(t, beat)/.12)
            phase = np.cumsum(2*np.pi*f/RATE)
            b = .105*np.sin(phase)+.019*np.sin(2*phase)
        else:
            f = frequency * (1+0.006*np.sin(2*np.pi*3*t))
            phase=np.cumsum(2*np.pi*f/RATE)
            b = (.103*np.sin(phase)+.026*np.sin(2*phase)+.009*np.sin(3*phase))*np.exp(-np.mod(t,beat/2)/.3)
        mask = (t >= i*beat) & (t < (i+1)*beat)
        # Match the exact beat envelope across all stereo room variants.
        env = np.minimum(1, np.minimum(t-i*beat, (i+1)*beat-t)/.015)
        mid[mask] += b[mask]*env[mask]
        if i % 2 == 0:
            cutoff = 870 if style == "Glisse" else 540
            put(side, (i+.35)*beat, .42, lambda x: (.066*np.sin(2*np.pi*cutoff*x)
                +.033*np.sin(2*np.pi*1.5*cutoff*x))*np.exp(-x/.15)*np.minimum(1,x/.013))
            put(mid, (i+.35)*beat, .42, lambda x: .018*np.sin(2*np.pi*(cutoff+2)*x)*np.exp(-x/.15)*np.minimum(1,x/.013))
    out=np.stack([mid+side, mid-side],axis=1)
    n=1920
    out[:n]*=np.linspace(0,1,n)[:,None]
    out[-n:]*=np.linspace(1,0,n)[:,None]
    return np.pad(out,((0,RATE//3),(0,0))).astype("<f4")


def rms(v):
    return float(np.sqrt(np.mean(v**2)))


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("renderer", type=Path)
    p.add_argument("profile", type=Path)
    p.add_argument("output", type=Path)
    a=p.parse_args()
    a.output.mkdir(exist_ok=False, parents=True)
    truth, report={},{}
    permutation=list(range(len(VARIANTS)))
    random.Random(20261209).shuffle(permutation)
    for style in ("Glisse","Boucle"):
        signal=loop(style)
        results=[]
        with tempfile.TemporaryDirectory() as td:
            io=Path(td)
            src=io/"input.raw"
            signal.tofile(src)
            for i,(room,early,expand,label) in enumerate(VARIANTS):
                dst=io/f"{i}.raw"
                log=subprocess.run([str(a.renderer.resolve()),str(a.profile.resolve()),str(src),
                    str(dst),str(room),str(early),str(expand)],capture_output=True,text=True,check=True)
                if "limiter_frames=0" not in log.stdout:
                    raise RuntimeError(log.stdout)
                v=np.fromfile(dst,dtype="<f4").astype("f8").reshape(-1,2)
                if v.shape!=signal.shape or not np.isfinite(v).all() or rms(v)<1e-8:
                    raise RuntimeError("Bad render")
                results.append((label,v))
        if any(np.array_equal(v,w) for i,(_,v) in enumerate(results) for _,w in results[:i]):
            raise RuntimeError("Two presets gave identical audio")
        target=min(0.055,*(0.30*rms(v)/np.max(np.abs(v)) for _,v in results))
        order=permutation if style=="Glisse" else permutation[1:]+permutation[:1]
        results=[results[i] for i in order]
        truth[style],report[style]={},{}
        for letter,(label,v) in zip("ABC",results):
            name=f"{style}-{letter}.wav"
            truth[style][letter]=label
            out=np.rint(v*target/rms(v)*32767).astype("<i2")
            raw=out.astype("f8")/32767.
            assert abs(rms(raw)/target-1)<0.001 and np.abs(raw).max()<0.301
            path=a.output/name
            with wave.open(str(path),"wb") as w:
                w.setparams((2,2,RATE,len(out),"NONE","not compressed"))
                w.writeframes(out.tobytes())
            report[style][letter]={"rms_dbfs":20*np.log10(rms(raw)),
                "peak_dbfs":20*np.log10(np.max(np.abs(raw))),
                "stereo_side_over_mid_db":20*np.log10(rms(raw[:,0]-raw[:,1])/rms(raw[:,0]+raw[:,1])),
                "sha256":hashlib.sha256(path.read_bytes()).hexdigest()}
    assert all(truth["Glisse"][x]!=truth["Boucle"][x] for x in "ABC")
    (a.output/"Correspondance.json").write_text(json.dumps(truth,indent=2,ensure_ascii=False),encoding="utf-8")
    (a.output/"Mesures.json").write_text(json.dumps(report,indent=2),encoding="utf-8")
    (a.output/"Écoute.txt").write_text(
        "Deux boucles originales ; trois rendus à niveau RMS stéréo égal par boucle.\n"
        "Commencer à volume bas. Désactiver la spatialisation du lecteur et de Windows : déjà binaural.\n"
        "Comparer A/B/C dans une seule boucle, sans ouvrir la correspondance avant de choisir.\n"
        "Écouter : profondeur, stabilité du centre et attaque du kick. Refaire sur l’autre boucle.\n"
        "Les lettres changent entre les boucles. Aucun traitement n’est installé ni appliqué par ces fichiers.\n"
        "HRTF D1 SADIE II, University of York Audio Lab (Apache 2.0). https://doi.org/10.5281/zenodo.10886409\n",
        encoding="utf-8")


if __name__=="__main__":
    main()
