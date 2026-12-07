"""DGX offline electrical measurement support. Never records, plays or changes drivers.
Requires numpy. Generate a quiet test WAV, then analyze independent recordings.
Not an AES17-certified analyzer: unweighted in-band residual, fixed sine fit.
"""
import argparse
import json
import math
from pathlib import Path
import tempfile
import wave
import numpy as np

RATE = 48000
TONE = 997.0

def db(value):
    return float(20*np.log10(max(float(value), 1e-15)))

def wav_read(path):
    with wave.open(str(path), "rb") as f:
        rate, channels, width, n = f.getframerate(), f.getnchannels(), f.getsampwidth(), f.getnframes()
        if rate != RATE or channels not in (1, 2) or width not in (2, 3, 4) or not 1 <= n <= RATE*120:
            raise ValueError("Require 48 kHz mono/stereo PCM16/24/32 WAV, at most 120 s")
        raw = f.readframes(n)
    if width == 3:
        b = np.frombuffer(raw, np.uint8).reshape(-1, 3).astype(np.int32)
        v = b[:,0] | (b[:,1] << 8) | (b[:,2] << 16)
        v = (v ^ 0x800000) - 0x800000
    else:
        v = np.frombuffer(raw, "<i2" if width == 2 else "<i4")
    return v.reshape(-1, channels).astype(np.float64)/(2**(width*8-1))

def wav_write(path, data):
    data = np.asarray(data, dtype=np.float64)
    if data.ndim == 1:
        data = data[:,None]
    if not np.isfinite(data).all() or np.max(np.abs(data)) >= 1:
        raise ValueError("Refuse invalid or clipped stimulus")
    q = np.rint(data*8388607).astype(np.int32).ravel()
    packed = np.column_stack((q & 255, (q>>8)&255, (q>>16)&255)).astype(np.uint8)
    with path.open("xb") as file, wave.open(file, "wb") as w:
        w.setnchannels(data.shape[1])
        w.setsampwidth(3)
        w.setframerate(RATE)
        w.writeframes(packed.tobytes())

def signal(level):
    if not -60 <= level <= -12:
        raise ValueError("Stimulus peak must be between -60 and -12 dBFS")
    t = np.arange(2*RATE)/RATE
    phase = 2*np.pi*(200*t + (5000-200)*t*t/4)
    marker = np.sin(phase)*np.sin(np.pi*t/2)**2
    tone = np.sin(2*np.pi*TONE*np.arange(5*RATE)/RATE)
    edge = np.sin(np.linspace(0,np.pi/2,2400))**2
    tone[:2400] *= edge
    tone[-2400:] *= edge[::-1]
    return np.concatenate((np.zeros(RATE), marker, np.zeros(RATE), tone, np.zeros(RATE)))*10**(level/20)

def sine_measure(x):
    # Fit the fundamental including small independent sample-clock error.
    # Minimize residual over a bounded frequency interval, then compute
    # harmonics and 20 Hz..20 kHz residual using a Hann-weighted FFT.
    if len(x) < RATE*2 or len(x) > RATE*20:
        raise ValueError("Select 2..20 seconds of steady 997 Hz tone")
    t = np.arange(len(x))/RATE
    centered = x - np.mean(x)
    w = np.hanning(len(x))
    power = np.abs(np.fft.rfft(centered*w))**2
    bins = np.fft.rfftfreq(len(x),1/RATE)
    candidates = np.flatnonzero((bins >= TONE-5)&(bins <= TONE+5))
    k = int(candidates[np.argmax(power[candidates])])
    if not 0 < k < len(power)-1:
        raise ValueError("Tone peak unavailable")
    lo, hi = max(TONE-5, bins[k]-RATE/len(x)), min(TONE+5,bins[k]+RATE/len(x))
    def fit(hz):
        phase = 2*np.pi*hz*t
        s, c = np.sin(phase), np.cos(phase)
        X = np.column_stack((s,c,np.ones(len(x))))
        # Weighted fit minimizes the same weighted residual used below.
        coef = np.linalg.solve(X.T@(w[:,None]*X), X.T@(w*x))
        residual = x-X@coef
        return float(np.sum(w*residual**2)),coef,residual
    for _ in range(24):
        p=(2*lo+hi)/3
        q=(lo+2*hi)/3
        if fit(p)[0] < fit(q)[0]: hi=q
        else: lo=p
    hz=(lo+hi)/2
    _, coef, residual=fit(hz)
    fundamental=float(np.hypot(coef[0],coef[1])/math.sqrt(2))
    if fundamental < 1e-6:
        raise ValueError("997 Hz signal too weak")
    spec=np.fft.rfft(residual*w)
    sq=np.abs(spec)**2
    inband=(bins>=20)&(bins<=20000)
    residual_rms=float(np.sqrt(2*np.sum(sq[inband])/(len(x)*np.sum(w*w))))
    harmonics=[]
    for h in range(2, int(20000//hz)+1):
        ph=2*np.pi*hz*h*t
        A=np.column_stack((np.sin(ph),np.cos(ph)))
        v=np.linalg.solve(A.T@(w[:,None]*A), A.T@(w*residual))
        harmonics.append(float(np.hypot(*v)/math.sqrt(2)))
    thd=math.sqrt(sum(v*v for v in harmonics))/fundamental
    return {"fundamental_hz":hz,"fundamental_rms_dbfs":db(fundamental),
            "peak_dbfs":db(np.max(np.abs(x))),"thd_db":db(thd),
            "thd_plus_noise_20hz_20khz_db":db(residual_rms/fundamental),
            "near_full_samples":int(np.count_nonzero(np.abs(x)>=0.999)),
            "adc_full_scale_warning":bool(np.max(np.abs(x))>=0.98)}

def correlation_delay(a,b,max_ms):
    # Synchronously recorded reference and DUT; linear FFT correlation.
    # Returns relative delay, never absolute driver round-trip latency.
    if len(a)!=len(b) or len(a)<RATE//2 or len(a)>RATE*20:
        raise ValueError("Require equal 0.5..20 s simultaneous marker tracks")
    a,b=a-np.mean(a),b-np.mean(b)
    if min(np.linalg.norm(a),np.linalg.norm(b))<1e-6:
        raise ValueError("Missing signal")
    n=1 << (2*len(a)-1).bit_length()
    corr=np.fft.irfft(np.fft.rfft(b,n)*np.conj(np.fft.rfft(a,n)),n)
    limit=min(len(a)-1,round(max_ms*RATE/1000))
    lags=np.arange(-limit,limit+1)
    v=corr[lags%n]
    order=np.argmax(np.abs(v))
    lag=int(lags[order])
    score=float(abs(v[order])/(np.linalg.norm(a)*np.linalg.norm(b)))
    if score<0.7 or abs(lag)==limit:
        raise ValueError("Ambiguous/weak correlation; repeat with complete chirp and correct channels")
    return {"relative_delay_samples":lag,"relative_delay_ms":lag*1000/RATE,
            "normalized_correlation":score,"inverted_polarity":bool(v[order]<0)}

def self_test():
    t=np.arange(3*RATE)/RATE
    x=.1*np.sin(2*np.pi*997*t)+.0001*np.sin(2*np.pi*1994*t)
    m=sine_measure(x)
    assert abs(m["fundamental_rms_dbfs"]-db(.1/math.sqrt(2)))<.02,m
    assert abs(m["thd_db"]+60)<.15,m
    assert abs(m["thd_plus_noise_20hz_20khz_db"]+60)<.2,m
    a=signal(-20)[RATE:3*RATE]
    b=np.concatenate((np.zeros(384),a[:-384]))*.5
    delay=correlation_delay(a,b,100)
    assert delay["relative_delay_samples"]==384,delay
    with tempfile.TemporaryDirectory() as d:
        path=Path(d)/"pcm24.wav"
        wav_write(path, x)
        assert np.max(np.abs(wav_read(path)[:,0]-x))<3e-7
    print(json.dumps({"synthetic_tone":m,"synthetic_delay":delay},indent=2))

def main():
    p=argparse.ArgumentParser(description=__doc__)
    sub=p.add_subparsers(dest="cmd",required=True)
    g=sub.add_parser("generate")
    g.add_argument("wav",type=Path)
    g.add_argument("--level",type=float,default=-24)
    a=sub.add_parser("tone")
    a.add_argument("wav",type=Path)
    a.add_argument("--channel",type=int,choices=(0,1),default=0)
    a.add_argument("--start",type=float,required=True,help="Start of steady tone in recorded WAV, seconds")
    a.add_argument("--seconds",type=float,default=3)
    a.add_argument("--adc-full-scale-vrms",type=float,help="Measured ADC sine full-scale RMS calibration")
    d=sub.add_parser("delay")
    d.add_argument("wav",type=Path,help="Stereo, simultaneous reference left and DUT right")
    d.add_argument("--start",type=float,required=True)
    d.add_argument("--seconds",type=float,default=3)
    d.add_argument("--max-ms",type=float,default=500)
    sub.add_parser("self-test")
    args=p.parse_args()
    if args.cmd=="self-test":
        self_test()
    elif args.cmd=="generate":
        x=signal(args.level)
        wav_write(args.wav,np.column_stack((x,x)))
        print("24-bit stereo stimulus: 1 s silence, 2 s chirp, 1 s silence, 5 s tone, 1 s silence")
    else:
        x=wav_read(args.wav)
        i,j=round(args.start*RATE),round((args.start+args.seconds)*RATE)
        if i<0 or j>len(x) or i>=j:
            raise ValueError("Invalid selected interval")
        if args.cmd=="tone":
            if args.channel>=x.shape[1]:
                raise ValueError("Channel absent")
            out=sine_measure(x[i:j,args.channel])
            if args.adc_full_scale_vrms is not None:
                if not math.isfinite(args.adc_full_scale_vrms) or args.adc_full_scale_vrms<=0:
                    raise ValueError("Invalid voltage calibration")
                out["fundamental_vrms"]=args.adc_full_scale_vrms*10**((out["fundamental_rms_dbfs"]+3.01029995664)/20)
        else:
            if x.shape[1]!=2 or not 1<=args.max_ms<=1000:
                raise ValueError("Delay requires stereo synchronous capture and 1..1000 ms window")
            out=correlation_delay(x[i:j,0],x[i:j,1],args.max_ms)
        print(json.dumps(out,indent=2,allow_nan=False))

if __name__=="__main__":
    main()
