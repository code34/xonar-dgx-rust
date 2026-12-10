"""Derive 96 kHz FIRs from checksum-verified 48 kHz HRIRs.
No audio stream resampling. FIR interpolation adds a common 32-sample
causal delay; no claim of measured ultrasonic response. LFE stays a
direct equal-ear path, as in the original profile.
"""
import argparse
from pathlib import Path
import numpy as np

def derive(source):
    if source.shape != (8,2,512) or not np.isfinite(source).all():
        raise ValueError("Invalid 48 kHz profile")
    n=np.arange(-32,33,dtype=np.float64)
    h=0.5*np.sinc(n/2)*np.hanning(65)
    h/=h.sum()
    result=np.zeros((8,2,1024),dtype="<f8")
    for ch in range(8):
        for ear in range(2):
            x=source[ch,ear]
            if ch==3:
                result[ch,ear,0]=x[0]
                if np.any(x[1:]!=0): raise ValueError("Unexpected LFE profile")
                continue
            active=np.flatnonzero(x)
            if not len(active): continue
            up=np.zeros(2*int(active[-1])+1)
            up[::2]=x[:int(active[-1])+1]
            y=np.convolve(up,h)
            if len(y)>1024: raise ValueError("Derived FIR would truncate")
            if not np.isclose(y.sum(),x.sum(),rtol=1e-8,atol=1e-10):
                raise ValueError("DC response changed")
            result[ch,ear,:len(y)]=y
    return result

def self_test():
    x=np.zeros((8,2,512))
    x[0,0,100]=.5
    x[0,1,112]=.5
    x[3,:,0]=.5
    y=derive(x)
    assert np.argmax(y[0,0])==232 and np.argmax(y[0,1])==256
    assert np.array_equal(y[3,:,0],x[3,:,0])
    assert np.allclose(y.sum(axis=2),x.sum(axis=2))
    # Transfer-function interpolation must preserve baseband magnitude.
    for f in (100,1000,8000,16000,18000):
        a=np.abs(np.dot(x[0,0],np.exp(-2j*np.pi*f*np.arange(512)/48000)))
        b=np.abs(np.dot(y[0,0],np.exp(-2j*np.pi*f*np.arange(1024)/96000)))
        assert abs(20*np.log10(b/a))<.2, (f,a,b)

if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("source",type=Path);p.add_argument("output",type=Path)
    a=p.parse_args()
    self_test()
    data=np.fromfile(a.source,dtype="<f8").reshape(8,2,512)
    with a.output.open("xb") as f: f.write(derive(data).tobytes())
    print("96 kHz derived profile:",a.output)
