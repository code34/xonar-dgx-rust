# Embedded in the signed lab installer. Bounded acknowledgment wait, no boot changes.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
[Windows.Forms.Application]::EnableVisualStyles()

$devices = @(Get-PnpDevice -PresentOnly | Where-Object { $_.InstanceId -like 'PCI\VEN_13F6&DEV_8788&SUBSYS_85211043*' })
if ($devices.Count -ne 1) { throw 'Exact DGX device not found' }
$service = (Get-PnpDeviceProperty -InstanceId $devices[0].InstanceId -KeyName DEVPKEY_Device_Service).Data
if ($service -ne 'xonar_dgx_probe') { throw 'Experimental DGX driver must be active' }
# Use the exact present PCI device, not a guessed endpoint path. The custom
# KS property accepts only mode/balance/mic settings and reads physical levels.
Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;
public static class DgxCodecControl {
    [DllImport("cfgmgr32.dll", CharSet=CharSet.Unicode, ExactSpelling=true)]
    static extern uint CM_Get_Device_Interface_List_SizeW(out uint n, ref Guid cls, string id, uint flags);
    [DllImport("cfgmgr32.dll", CharSet=CharSet.Unicode, ExactSpelling=true)]
    static extern uint CM_Get_Device_Interface_ListW(ref Guid cls, string id, IntPtr list, uint n, uint flags);
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true, ExactSpelling=true)]
    static extern SafeFileHandle CreateFileW(string path, uint access, uint share, IntPtr sec, uint creation, uint flags, IntPtr template);
    [DllImport("kernel32.dll", SetLastError=true)]
    static extern bool DeviceIoControl(SafeFileHandle h, uint code, byte[] input, uint inputSize,
        [In, Out] byte[] value, uint valueSize, out uint returned, IntPtr overlapped);
    static SafeFileHandle Open(string id) {
        Guid cls = new Guid("DDA54A40-1E4C-11D1-A050-405705C10000");
        uint n;
        if (CM_Get_Device_Interface_List_SizeW(out n, ref cls, id, 0) != 0 || n < 2 || n > 65536)
            throw new InvalidOperationException("DGX topology unavailable.");
        IntPtr p = Marshal.AllocHGlobal(checked((int)n * 2));
        try {
            if (CM_Get_Device_Interface_ListW(ref cls, id, p, n, 0) != 0)
                throw new InvalidOperationException("DGX topology enumeration failed.");
            string[] paths = Marshal.PtrToStringUni(p, (int)n).Split(new char[]{'\0'}, StringSplitOptions.RemoveEmptyEntries);
            string selected = null;
            foreach (string path in paths) {
                if (!path.EndsWith("\\DgxVirtualTopology", StringComparison.OrdinalIgnoreCase)) continue;
                if (selected != null) throw new InvalidOperationException("Ambiguous DGX topology.");
                selected = path;
            }
            if (selected == null) throw new InvalidOperationException("DGX topology not found.");
            SafeFileHandle h = CreateFileW(selected, 0xC0000000, 3, IntPtr.Zero, 3, 0, IntPtr.Zero);
            if (h.IsInvalid) { int error = Marshal.GetLastWin32Error(); h.Dispose(); throw new Win32Exception(error); }
            return h;
        } finally { Marshal.FreeHGlobal(p); }
    }
    static void Property(SafeFileHandle h, uint verb, byte[] value, uint propertyId = 0) {
        byte[] input = new byte[24];
        Buffer.BlockCopy(new Guid("a3eb9481-31a7-4c58-a72d-8c55d19af260").ToByteArray(),0,input,0,16);
        Buffer.BlockCopy(BitConverter.GetBytes(propertyId),0,input,16,4);
        Buffer.BlockCopy(BitConverter.GetBytes(verb),0,input,20,4);
        uint returned;
        if (!DeviceIoControl(h, 0x002f0003, input, 24, value, (uint)value.Length, out returned, IntPtr.Zero))
            throw new Win32Exception(Marshal.GetLastWin32Error());
        if (verb == 1 && returned != (uint)value.Length) throw new InvalidOperationException("Invalid codec readback length.");
    }
    public static byte[] Read(string id) {
        using (SafeFileHandle h = Open(id)) {
            byte[] value = new byte[4];
            Property(h, 1, value);
            return value;
        }
    }
    public static byte[] ReadPlaybackPath(string id) {
        using (SafeFileHandle h = Open(id)) {
            byte[] value = new byte[32];
            Property(h, 1, value, 1);
            if (BitConverter.ToUInt32(value,0)!=1) throw new InvalidOperationException("Unknown playback snapshot version.");
            return value;
        }
    }
    public static int ReadMicSource(string id) {
        using (SafeFileHandle h = Open(id)) {
            byte[] actual = new byte[4];
            Property(h, 1, actual, 2);
            int source = BitConverter.ToInt32(actual,0);
            if (source < 0 || source > 1) throw new InvalidOperationException("Unknown microphone input.");
            return source;
        }
    }
    public static void SelectMicSource(string id, int source) {
        if (source < 0 || source > 1) throw new ArgumentOutOfRangeException();
        using (SafeFileHandle h = Open(id)) {
            Property(h, 2, BitConverter.GetBytes(source), 2);
            byte[] actual = new byte[4];
            Property(h, 1, actual, 2);
            if (BitConverter.ToInt32(actual,0) != source) throw new InvalidOperationException("Microphone source readback differs.");
        }
    }
    public static int ReadHeadphoneOutput(string id) {
        using (SafeFileHandle h=Open(id)) {
            byte[] actual=new byte[4]; Property(h,1,actual,3);
            int route=BitConverter.ToInt32(actual,0);
            if(route<0 || route>1) throw new InvalidOperationException("Unknown headphone output preference.");
            return route;
        }
    }
    public static void SelectHeadphoneOutput(string id,int route) {
        if(route<0 || route>1) throw new ArgumentOutOfRangeException();
        using(SafeFileHandle h=Open(id)) {
            Property(h,2,BitConverter.GetBytes(route),3);
            byte[] actual=new byte[4]; Property(h,1,actual,3);
            if(BitConverter.ToInt32(actual,0)!=route) throw new InvalidOperationException("Headphone output preference not confirmed.");
        }
    }
    public static byte[] ApplyHeadphone(string id,int mode,int balance) {
        if(mode<0 || mode>3 || balance<0 || balance>48) throw new ArgumentOutOfRangeException();
        using(SafeFileHandle h=Open(id)) {
            byte[] value=new byte[8];
            Buffer.BlockCopy(new int[]{mode,balance},0,value,0,8);
            Property(h,2,value,4);
            byte[] actual=new byte[4];
            Property(h,1,actual,4);
            int gain=new int[]{8,32,14,0}[mode];
            int a=gain+Math.Max(0,balance-24), b=gain+Math.Max(0,24-balance);
            if(actual[0]!=a || actual[1]!=b) throw new InvalidOperationException("DAC readback differs from requested levels.");
            return actual;
        }
    }
    public static void ApplyMicGain(string id, int mic) {
        if (mic < 0 || mic > 48) throw new ArgumentOutOfRangeException();
        using (SafeFileHandle h = Open(id)) {
            Property(h, 2, BitConverter.GetBytes(mic), 5);
            byte[] actual = new byte[4];
            Property(h, 1, actual, 5);
            int pga = (mic-24)&63;
            if (actual[2]!=pga || actual[3]!=pga)
                throw new InvalidOperationException("Microphone PGA readback differs.");
        }
    }
    public static byte[] Apply(string id, int mode, int balance, int mic) {
        if (mode < 0 || mode > 3 || balance < 0 || balance > 48 || mic < 0 || mic > 48)
            throw new ArgumentOutOfRangeException();
        using (SafeFileHandle h = Open(id)) {
            byte[] value = new byte[12];
            Buffer.BlockCopy(new int[]{mode,balance,mic},0,value,0,12);
            Property(h, 2, value);
            byte[] actual = new byte[4];
            Property(h, 1, actual);
            int gain = new int[]{8,32,14,0}[mode];
            int a = gain + Math.Max(0,balance-24), b = gain + Math.Max(0,24-balance);
            int pga = (mic-24)&63;
            if (actual[0]!=a || actual[1]!=b || actual[2]!=pga || actual[3]!=pga)
                throw new InvalidOperationException("Codec readback differs from requested levels.");
            return actual;
        }
    }
}
'@
Add-Type -ReferencedAssemblies 'System.dll','System.Core.dll','System.Drawing.dll','System.Windows.Forms.dll' -TypeDefinition @'
// DGX_METER_TYPES_BEGIN
using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Diagnostics;
using System.IO;
using System.IO.MemoryMappedFiles;
using System.Security.AccessControl;
using System.Security.Principal;
using System.Threading;
using System.Windows.Forms;
using System.Runtime.InteropServices;

// Native thumb dragging, wheel and keyboard remain unchanged. A click on
// the channel instead jumps to the nearest actual integer position.
public sealed class DgxPreciseTrackBar : TrackBar {
    [StructLayout(LayoutKind.Sequential)]
    struct Rect { public int Left,Top,Right,Bottom; }
    [DllImport("user32.dll", EntryPoint="SendMessageW")]
    static extern IntPtr Send(IntPtr h,int m,IntPtr w,IntPtr l);
    [DllImport("user32.dll", EntryPoint="SendMessageW")]
    static extern IntPtr SendRect(IntPtr h,int m,IntPtr w,ref Rect r);
    const int GetPos=0x400, SetPos=0x405, GetThumbRect=0x419;
    bool absoluteDrag;
    int start,end;
    Rect Thumb() { Rect r=new Rect(); SendRect(Handle,GetThumbRect,IntPtr.Zero,ref r); return r; }
    int Center(Rect r) { return Orientation==Orientation.Vertical ? (r.Top+r.Bottom)/2 : (r.Left+r.Right)/2; }
    // Read the native thumb centers at both endpoints. Native position
    // writes do not raise managed ValueChanged; restore before returning.
    void ReadAxis() {
        IntPtr saved=Send(Handle,GetPos,IntPtr.Zero,IntPtr.Zero);
        try {
            Send(Handle,SetPos,new IntPtr(1),new IntPtr(Minimum)); start=Center(Thumb());
            Send(Handle,SetPos,new IntPtr(1),new IntPtr(Maximum)); end=Center(Thumb());
        } finally { Send(Handle,SetPos,new IntPtr(1),saved); }
        if (Orientation==Orientation.Vertical ||
            (Orientation==Orientation.Horizontal && RightToLeft==RightToLeft.Yes && !IsMirrored)) {
            int temp=start; start=end; end=temp;
        }
    }
    public Point PointForValue(int value) {
        ReadAxis();
        Rect r=Thumb();
        double f=Maximum==Minimum?0:(double)(value-Minimum)/(Maximum-Minimum);
        int p=(int)Math.Round(start+(end-start)*f);
        return Orientation==Orientation.Vertical ? new Point((r.Left+r.Right)/2,p) : new Point(p,(r.Top+r.Bottom)/2);
    }
    void SetAt(Point p) {
        if(end==start) return;
        int axis=Orientation==Orientation.Vertical?p.Y:p.X;
        double fraction=Math.Max(0,Math.Min(1,(double)(axis-start)/(end-start)));
        int next=Minimum+(int)Math.Round(fraction*(Maximum-Minimum),MidpointRounding.AwayFromZero);
        if(next!=Value) { Value=next; OnScroll(EventArgs.Empty); }
    }
    static Point Decode(IntPtr l) { long v=l.ToInt64(); return new Point(unchecked((short)v),unchecked((short)(v>>16))); }
    protected override void WndProc(ref Message m) {
        const int Down=0x201, Up=0x202, Move=0x200, CaptureChanged=0x215;
        if(m.Msg==Down && Enabled) {
            Point p=Decode(m.LParam); Rect r=Thumb();
            if(!Rectangle.FromLTRB(r.Left,r.Top,r.Right,r.Bottom).Contains(p)) {
                Focus(); ReadAxis(); absoluteDrag=true; Capture=true; SetAt(p); m.Result=IntPtr.Zero; return;
            }
        }
        if(absoluteDrag && m.Msg==Move) { SetAt(Decode(m.LParam)); m.Result=IntPtr.Zero; return; }
        if(absoluteDrag && m.Msg==Up) {
            SetAt(Decode(m.LParam)); absoluteDrag=false; Capture=false; m.Result=IntPtr.Zero; return;
        }
        if(m.Msg==CaptureChanged) absoluteDrag=false;
        base.WndProc(ref m);
    }
}
public sealed class DgxMeterSession : IDisposable {
    public readonly byte[] Token = Guid.NewGuid().ToByteArray();
    MemoryMappedFile map;
    MemoryMappedViewAccessor view;
    Mutex mutex;
    public DgxMeterSession() {
        string suffix = BitConverter.ToString(Token).Replace("-", "").ToLowerInvariant();
        try {
            var security = new MemoryMappedFileSecurity();
            var lockSecurity = new MutexSecurity();
            var user = WindowsIdentity.GetCurrent().User;
            security.AddAccessRule(new AccessRule<MemoryMappedFileRights>(user, MemoryMappedFileRights.FullControl, AccessControlType.Allow));
            lockSecurity.AddAccessRule(new MutexAccessRule(user, MutexRights.FullControl, AccessControlType.Allow));
            foreach (string sid in new string[]{"S-1-5-19", "S-1-5-18"}) {
                var identity = new SecurityIdentifier(sid);
                security.AddAccessRule(new AccessRule<MemoryMappedFileRights>(identity, MemoryMappedFileRights.ReadWrite, AccessControlType.Allow));
                lockSecurity.AddAccessRule(new MutexAccessRule(identity, MutexRights.Synchronize | MutexRights.Modify, AccessControlType.Allow));
            }
            bool created;
            mutex = new Mutex(false, "Global\\DgxMeterLockV4-" + suffix, out created, lockSecurity);
            if (!created) throw new InvalidOperationException("Meter mutex already exists.");
            map = MemoryMappedFile.CreateNew("Global\\DgxMetersV4-" + suffix, 104,
                MemoryMappedFileAccess.ReadWrite, MemoryMappedFileOptions.None,
                security, HandleInheritability.None);
            view = map.CreateViewAccessor(0, 104, MemoryMappedFileAccess.ReadWrite);
            view.Write(100, Environment.TickCount);
        } catch { Dispose(); throw; }
    }
    public int[] ReadAndReset() {
        bool held = false;
        try {
            try { held = mutex.WaitOne(0); }
            catch (AbandonedMutexException) { held = true; }
            if (!held) return null;
            var data = new int[25];
            view.ReadArray(0, data, 0, data.Length);
            for (int i=0;i<25;i++) view.Write(i*4,0);
            view.Write(100,Environment.TickCount);
            return data;
        } finally { if (held) mutex.ReleaseMutex(); }
    }
    public void Dispose() {
        if (view != null) { view.Dispose(); view = null; }
        if (map != null) { map.Dispose(); map = null; }
        if (mutex != null) { mutex.Dispose(); mutex = null; }
    }
}
public sealed class DgxChild : IDisposable {
    Process process;
    readonly object sync = new object();
    string last = "", result = "";
    public string Last { get { lock(sync) return last; } }
    public string Result { get { lock(sync) return result; } }
    public bool Done { get { return process == null || process.HasExited; } }
    public void Finish() { if (process != null && process.HasExited) process.WaitForExit(); }
    public int ExitCode { get { return process == null ? -1 : process.ExitCode; } }
    public DgxChild(string path, string arguments) {
        process = new Process();
        process.StartInfo = new ProcessStartInfo(path, arguments) {
            UseShellExecute=false, CreateNoWindow=true, RedirectStandardOutput=true, RedirectStandardError=true
        };
        DataReceivedEventHandler handler = delegate(object sender, DataReceivedEventArgs e) {
            if (e.Data == null) return;
            lock(sync) {
                last = e.Data;
                if (!e.Data.StartsWith("METER ", StringComparison.Ordinal)) {
                    result += e.Data + Environment.NewLine;
                    if (result.Length > 4096) result = result.Substring(result.Length-4096);
                }
            }
        };
        process.OutputDataReceived += handler;
        process.ErrorDataReceived += handler;
        try {
            if (!process.Start()) throw new InvalidOperationException("Diagnostic start failed.");
            process.BeginOutputReadLine();
            process.BeginErrorReadLine();
        } catch { Dispose(); throw; }
    }
    public void Dispose() {
        if (process != null) {
            try { if (!process.HasExited) { process.Kill(); process.WaitForExit(500); } else process.WaitForExit(500); }
            catch (InvalidOperationException) {}
            catch (System.ComponentModel.Win32Exception) {}
            finally { process.Dispose(); process=null; }
        }
    }
}
public sealed class DgxMeterDisplay : Control {
    readonly int style;
    public bool English {get;set;}
    string Tr(string fr,string en) {return English?en:fr;}
    int[] data = new int[25];
    double mic = -1, win = -1;
    double[] hold = new double[2];
    bool limiter, near;
    int lastLive = 0, lastLimit=0, lastNear=0, lastInputNear=0, lastMicNear=0;
    int channels = 0;
    readonly Color dim=Color.FromArgb(43,54,60), ink=Color.FromArgb(222,232,235);
    readonly Color teal=Color.FromArgb(103,201,187), amber=Color.FromArgb(241,183,91), red=Color.FromArgb(236,102,100);
    public DgxMeterDisplay(int kind) {
        style=kind; BackColor=Color.FromArgb(22,25,28);
        Font=new Font("Segoe UI",9f);
        SetStyle(ControlStyles.AllPaintingInWmPaint|ControlStyles.UserPaint|ControlStyles.OptimizedDoubleBuffer,true);
    }
    public static double Db(double v) { return 20*Math.Log10(Math.Max(0.001,v)); }
    static double Unit(double v) { return Math.Min(1,Math.Max(0,(Db(v)+60)/60)); }
    static double Val(int v) { return Math.Max(0,Math.Min(8,v/1000000.0)); }
    public void UpdateLevels(int[] values,double capture,double render) {
        int now=Environment.TickCount;
        mic=capture; win=render;
        if (values!=null && values.Length==25) {
            data=values;
            if (values[15]>0) { lastLive=now; channels=values[14]; }
            if (values[12]>0) lastLimit=now;
            if (values[13]>0) lastNear=now;
            if (values[16]>0) lastInputNear=now;
            for (int i=0;i<2;i++) hold[i]=Math.Max(Val(values[8+i]),hold[i]*0.89);
        }
        if (mic>=0.999) lastMicNear=now;
        limiter=lastLimit!=0 && unchecked(now-lastLimit)<1500;
        near=lastNear!=0 && unchecked(now-lastNear)<1500;
        Invalidate();
    }
    static string Level(double v) { return v<0 ? "N/D" : (v<0.001 ? "<= -60 dBFS" : Db(v).ToString("0.0")+" dBFS"); }
    Color Signal(double v) { return v>=0.999?red:v>=0.707?amber:teal; }
    void TextAt(Graphics g,string value,float x,float y,Color color) {
        using(var brush=new SolidBrush(color)) g.DrawString(value,Font,brush,x,y);
    }
    void Bar(Graphics g,float x,float y,float width,double peak,double rms,double held) {
        using(var b=new SolidBrush(dim)) g.FillRectangle(b,x,y,width,15);
        for (int i=0;i<36;i++) {
            double threshold=Math.Pow(10,(-60+(i+1)*60/36.0)/20);
            Color color=threshold>=0.999?red:threshold>=0.707?amber:teal;
            if (Unit(peak) < (i+1)/36.0) continue;
            using(var b=new SolidBrush(color)) g.FillRectangle(b,x+i*width/36,y,width/36-2,15);
        }
        if(rms>=0) using(var p=new Pen(Color.White,2)) g.DrawLine(p,x+(float)Unit(rms)*width,y,x+(float)Unit(rms)*width,y+15);
        if(held>0) using(var p=new Pen(amber,1)) g.DrawLine(p,x+(float)Unit(held)*width,y-2,x+(float)Unit(held)*width,y+18);
    }
    protected override void OnPaint(PaintEventArgs e) {
        base.OnPaint(e);
        var g=e.Graphics; g.SmoothingMode=SmoothingMode.AntiAlias;
        int now=Environment.TickCount;
        bool active=lastLive!=0 && unchecked(now-lastLive)<1500;
        if(style==1) {
            TextAt(g,Tr("MIC HEALTH  /  crête Windows","MIC HEALTH / Windows peak"),3,2,ink);
            Bar(g,3,28,Width-160,Math.Max(0,mic),-1,0);
            TextAt(g,Level(mic),Width-145,26,ink);
            bool hot=lastMicNear!=0 && unchecked(now-lastMicNear)<1500;
            TextAt(g,hot?Tr("PLEINE ÉCHELLE : réduire le PGA","FULL SCALE: reduce PGA"):mic<0?Tr("Capture indisponible","Capture unavailable"):mic<0.001?Tr("Silence / flux inactif","Silence / inactive stream"):mic<0.032?Tr("Niveau faible","Low level"):Tr("Niveau détecté","Signal detected"),3,49,hot?red:teal);
            return;
        }
        if(style==0) {
            TextAt(g,Tr("APO • dBTP estimé : ","APO • estimated dBTP: ")+(active?Db(Val(data[17])).ToString("0.0"):"N/D")+Tr("   Entrée : ","   Input: ")+(active?Level(Val(data[23])):"N/D")+Tr("   Marge EQ : -","   EQ reserve: -")+(active?data[24].ToString():"?")+" dB",3,2,ink);
            for(int i=0;i<2;i++) {
                double peak=active?Val(data[8+i]):-1, rms=active?Math.Sqrt(Val(data[10+i])):-1;
                float y=27+32*i;
                TextAt(g,i==0?"L":"R",3,y,ink);
                Bar(g,24,y+2,Width-245,Math.Max(0,peak),rms,active?hold[i]:0);
                TextAt(g,Level(peak)+" / "+Level(rms),Width-212,y,ink);
            }
            TextAt(g,!active?Tr("APO sans mesure récente • Windows : ","No recent APO measure • Windows: ")+Level(win):
                (limiter?Tr("LIMITEUR ","LIMITER ")+Db(Math.Max(0.001,1-Val(data[18]))).ToString("0.0")+" dB   ":Tr("Limiteur inactif   ","Limiter inactive   "))+(near?Tr("PLEINE ÉCHELLE SORTIE","OUTPUT FULL SCALE"):Tr("Marge mesurée","Measured headroom")),3,91,limiter||near?amber:teal);
            return;
        }
        // Measured virtual speaker activity after expansion, before HRTF.
        TextAt(g,active?Tr("SCÈNE DSP • ","DSP SCENE • ")+channels+Tr(" canaux (max. par flux)"," channels (max per stream)"):Tr("SCÈNE DSP • aucune mesure récente","DSP SCENE • no recent measure"),3,0,ink);
        float cx=Width*0.34f,cy=Height*0.52f,r=Math.Min(Height*0.27f,Width*0.22f);
        using(var p=new Pen(dim,1)) { g.DrawEllipse(p,cx-r,cy-r,r*2,r*2); g.DrawEllipse(p,cx-r/2,cy-r/2,r,r); }
        string[] labels={"FL","FR","C","LFE","BL","BR","SL","SR"};
        double[] angles={-120,-60,-90,90,135,45,180,0};
        for(int i=0;i<8;i++) {
            bool exists=active && i<channels;
            double v=exists?Val(data[i]):0;
            float x=cx+(float)Math.Cos(angles[i]*Math.PI/180)*r;
            float y=cy+(float)Math.Sin(angles[i]*Math.PI/180)*r;
            float size=10+(float)Unit(v)*22;
            using(var b=new SolidBrush(v>0.001?Signal(v):dim)) g.FillEllipse(b,x-size/2,y-size/2,size,size);
            TextAt(g,labels[i],x-10,y+(i==2?-27:13),exists?ink:Color.Gray);
        }
        float ox=Width*0.74f,oy=cy,rr=r*0.78f;
        double l=active?Val(data[8]):0, right=active?Val(data[9]):0;
        float offset=(float)((right-l)/Math.Max(0.0001,l+right))*rr*0.65f;
        float diameter=12+(float)Unit(Math.Max(l,right))*rr;
        using(var p=new Pen(dim,1)) { g.DrawEllipse(p,ox-rr,oy-rr,rr*2,rr*2); g.DrawLine(p,ox-rr,oy,ox+rr,oy); }
        using(var b=new SolidBrush(Color.FromArgb(150,teal))) g.FillEllipse(b,ox+offset-diameter/2,oy-diameter/2,diameter,diameter);
        TextAt(g,"BALANCE L / R",ox-58,oy+rr+10,ink);
        TextAt(g,Tr("Pas une mesure de localisation","Not a localization measurement"),ox-92,oy+rr+30,Color.Gray);
        if(lastInputNear!=0 && unchecked(now-lastInputNear)<1500) TextAt(g,Tr("ENTRÉE PROCHE DE 0 dBFS","INPUT NEAR 0 dBFS"),3,Height-22,amber);
    }
}
// DGX_METER_TYPES_END
'@
$root = [Microsoft.Win32.RegistryKey]::OpenBaseKey([Microsoft.Win32.RegistryHive]::LocalMachine,[Microsoft.Win32.RegistryView]::Registry64)
$keyName = 'SOFTWARE\code34\XonarDgxRust'
$current = 0
$currentMode = 0
$currentDirect = 0
$currentMic = 24
$currentMicSource = 0
$currentHeadphoneOutput = 0
$currentBalance = 24
$currentBands = [int[]]::new(10)
$currentSpatial = 100
$currentHeadphoneCorrection = 0
$currentDirectionalRoom = 0
$currentExpansionPolicy = 1
$currentScene = [uint64]0
function Test-SceneWord([uint64]$word) {
    for ($i=0; $i -lt 8; $i++) {
        $angle = ($word -shr (7*$i)) -band 31
        if ($angle -ge 24 -or ($i -eq 3 -and $angle -ne 0)) { return $false }
    }
    return $true
}
function Read-Setting($key,$name,$default,$maximum) {
    if ($null -eq $key) { return $default }
    $v = $key.GetValue($name,$default)
    if ($v -is [int] -and $v -ge 0 -and $v -le $maximum) { return $v }
    return $default
}
$key = $root.OpenSubKey($keyName)
if ($null -ne $key) {
    try {
        $current = Read-Setting $key 'MakeupGainDb' 0 24
        $currentMode = Read-Setting $key 'HeadphoneMode' 0 3
        $currentDirect = Read-Setting $key 'DirectStereo' 0 1
        $currentMic = Read-Setting $key 'MicGainCode' 24 48
        $currentMicSource = Read-Setting $key 'MicSource' 0 1
        $currentHeadphoneOutput = Read-Setting $key 'HeadphoneOutput' 0 1
        $currentBalance = Read-Setting $key 'DacBalanceCode' 24 48
        $currentDirectionalRoom = Read-Setting $key 'DirectionalRoomV1' 0 3
        $currentExpansionPolicy = Read-Setting $key 'ExpansionPolicyV1' 1 1
        $correctionWord = Read-Setting $key 'HeadphoneCorrectionV1' 0 65535
        if (($correctionWord -band 255) -le 1 -and ($correctionWord -shr 8) -le 100) {
            $currentHeadphoneCorrection = $correctionWord
        }

        $blob = $key.GetValue('EqBands',$null)
        if ($blob -is [byte[]] -and $blob.Length -eq 40) {
            $decoded = [int[]]::new(10)
            [Buffer]::BlockCopy($blob,0,$decoded,0,40)
            if (@($decoded | Where-Object { $_ -lt -12 -or $_ -gt 12 }).Count -eq 0) { $currentBands = $decoded }
        }
        $live = $key.GetValue('LiveDspSettings',$null)
        if ($live -is [byte[]] -and ($live.Length -eq 52 -or $live.Length -eq 68 -or $live.Length -eq 72 -or $live.Length -eq 80)) {
            $decoded = [int[]]::new(13)
            [Buffer]::BlockCopy($live,0,$decoded,0,52)
            if ((($live.Length -eq 52 -and $decoded[0] -eq 1) -or ($live.Length -eq 68 -and $decoded[0] -eq 2) -or ((($live.Length -eq 72 -and $decoded[0] -eq 3) -or ($live.Length -eq 80 -and $decoded[0] -eq 4 -and (Test-SceneWord ([BitConverter]::ToUInt64($live,72))))) -and [BitConverter]::ToInt32($live,68) -ge 0 -and [BitConverter]::ToInt32($live,68) -le 100)) -and $decoded[1] -ge 0 -and $decoded[1] -le 1 -and $decoded[2] -ge 0 -and $decoded[2] -le 24 -and @($decoded[3..12] | Where-Object { $_ -lt -12 -or $_ -gt 12 }).Count -eq 0) {
                $currentDirect = $decoded[1]
                $current = $decoded[2]
                $currentBands = [int[]]$decoded[3..12]
                if ($decoded[0] -ge 3) { $currentSpatial = [BitConverter]::ToInt32($live,68) }
                if ($decoded[0] -eq 4) { $currentScene = [BitConverter]::ToUInt64($live,72) }
            }
        }
    } finally { $key.Dispose() }
}

# DGX_LOCALIZATION_BEGIN
$script:en = @{
    'Écoute' = 'Listening'
    'Casque' = 'Headphone'
    'Égaliseur' = 'Equalizer'
    'Microphone' = 'Microphone'
    'Scène' = 'Scene'
    'Enceintes' = 'Speakers'
    'Système' = 'System'
    'Réglages essentiels de la sortie casque.' = 'Essential headphone output settings.'
    'Mode de traitement' = 'Processing mode'
    'Surround / DSP (automatique)' = 'Surround / DSP (automatic)'
    'Direct Hi-Fi (sans spatialisation)' = 'Direct Hi-Fi (no spatial processing)'
    'Direct : stéréo sans DSP ; les flux 5.1/7.1 sont mixés en stéréo sans filtre binaural.' = 'Direct: stereo without DSP; 5.1/7.1 streams are downmixed without binaural filtering.'
    'Niveau casque · DAC CS4245' = 'Headphone level · CS4245 DAC'
    'Réglage actuel (-4 dB)' = 'Current setting (-4 dB)'
    'Exciter : DAC 0 dB (ampli non vérifié)' = 'Exciter: DAC 0 dB (amplifier unverified)'
    'Gain DSP facultatif (0 dB recommandé)' = 'Optional DSP gain (0 dB recommended)'
    'Balance DAC (atténuation uniquement)' = 'DAC balance (attenuation only)'
    'Centre' = 'Center'
    'Droite : {0} dB' = 'Right: {0} dB'
    'Gauche : -{0} dB' = 'Left: -{0} dB'
    'Limiteur dynamique (désactiver pour comparaison à faible gain)' = 'Dynamic limiter (disable for low-gain comparison)'
    '10 bandes · presets modérés · niveau préservé avec limiteur.' = '10 bands · restrained presets · level preserved with limiter.'
    'Neutre' = 'Flat'
    'Précision' = 'Precision'
    'Naturel' = 'Natural'
    'Classique' = 'Classical'
    'Voix' = 'Vocals'
    'Jeux' = 'Gaming'
    'Basses profondes' = 'Deep bass'
    'Acoustique' = 'Acoustic'
    'Douceur' = 'Smooth'
    'Écoute en V' = 'V-shaped'
    'Personnalisé' = 'Custom'
    'Profil musical' = 'Music preset'
    'Réinitialiser' = 'Reset'
    '±12 dB · marge fixe seulement sans limiteur ; Direct contourne l''EQ.' = '±12 dB · fixed reserve only without limiter; Direct bypasses EQ.'
    'Profil EQ invalide.' = 'Invalid EQ preset.'
    'Profil EQ non chargé.' = 'EQ preset not loaded.'
    'Entrée physique' = 'Physical input'
    'Micro arrière' = 'Rear microphone'
    'Micro façade' = 'Front microphone'
    'Entrée micro non confirmée : ' = 'Microphone input not confirmed: '
    'Gain matériel de capture · PGA CS4245' = 'Hardware recording gain · CS4245 PGA'
    '±12 dB par pas de 0,5 dB. Cliquez sur Appliquer avant le test.' = '±12 dB in 0.5 dB steps. Click Apply before testing.'
    'Volume du retour (logiciel, pas le gain de capture)' = 'Monitor level (software, not capture gain)'
    'Retour limité à -12 dB au maximum, sans normalisation.' = 'Monitoring limited to -12 dB maximum, no normalization.'
    'Test + réécoute 5 s' = 'Test + replay 5 s'
    'Écoute directe 30 s' = 'Live monitor 30 s'
    'Arrêter' = 'Stop'
    'Entrées' = 'Inputs'
    'Test en mémoire vive. Casque uniquement ; baissez le volume Windows.' = 'RAM-only test. Headphones only; lower Windows volume.'
    'Mesurer capture 5 s' = 'Measure capture 5 s'
    'Retour logiciel WASAPI, sans annulation d''écho ni sidetone matériel.' = 'WASAPI software monitoring, no echo cancellation or hardware sidetone.'
    'Signature du diagnostic non vérifiée.' = 'Diagnostic signature not verified.'
    'Appliquez le changement d''entrée avant le test.' = 'Apply the input change before testing.'
    'Utilisez uniquement un casque, volume Windows bas. Le test ouvre le micro. Aucun fichier audio ne sera écrit.' = 'Use headphones only, with low Windows volume. This test opens the microphone. No audio files will be written.'
    'Retour micro' = 'Microphone monitoring'
    'Mesure du signal de capture pendant cinq secondes, sans retour.' = 'Measuring the capture signal for five seconds, without monitoring.'
    'Retour logiciel actif (30 s maximum). Parlez normalement.' = 'Software monitoring active (30 s maximum). Speak normally.'
    'Parlez pendant cinq secondes ; réécoute automatique ensuite.' = 'Speak for five seconds; automatic replay follows.'
    'Retour arrêté.' = 'Monitoring stopped.'
    'Scène sonore' = 'Soundstage'
    'Spatialisation HRTF stéréo, 5.1 et 7.1.' = 'HRTF spatial audio for stereo, 5.1 and 7.1.'
    'Spatialisation' = 'Spatialization'
    '100 % : HRTF. 0 % : mixage sans HRTF. La pièce reste indépendante. Direct ignore les deux.' = '100%: HRTF. 0%: mix without HRTF. Room remains independent. Direct bypasses both.'
    'Acoustique de pièce (modèle indépendant)' = 'Room acoustics (independent model)'
    'Sans pièce' = 'Room off'
    'Petite pièce amortie' = 'Small damped room'
    'Pièce moyenne' = 'Medium room'
    'Grande pièce' = 'Large room'
    'Précision : réduire les réflexions tardives' = 'Precision: reduce late reflections'
    'Profil anatomique HRTF (comparaison à chaud)' = 'Anatomical HRTF profile (live comparison)'
    'Élargir la stéréo en 7.1 · graves préservés à l''avant' = 'Expand stereo to 7.1 · keep bass up front'
    'Enceintes virtuelles' = 'Virtual speakers'
    'Déplacement des canaux avant HRTF · indépendant de Dolby.' = 'Channel positioning before HRTF · independent of Dolby.'
    'Activer le Virtual Speaker Shifter' = 'Enable Virtual Speaker Shifter'
    'Canal à déplacer' = 'Channel to position'
    'Avant gauche (FL)' = 'Front left (FL)'
    'Avant droite (FR)' = 'Front right (FR)'
    'Centre (FC)' = 'Center (FC)'
    'Caisson (LFE)' = 'Subwoofer (LFE)'
    'Arrière gauche (BL)' = 'Back left (BL)'
    'Arrière droite (BR)' = 'Back right (BR)'
    'Latéral gauche (SL)' = 'Side left (SL)'
    'Latéral droite (SR)' = 'Side right (SR)'
    'Décalage angulaire (par pas de 15°)' = 'Angular offset (15° steps)'
    'Distance relative · atténuation par canal' = 'Relative distance · per-channel attenuation'
    'Rotation +15°' = 'Rotate +15°'
    'Rotation -15°' = 'Rotate -15°'
    'Configuration des enceintes invalide.' = 'Invalid speaker configuration.'
    'Appliquer : transition à chaud. Positif = rotation vers la gauche. En mode Direct, le Shifter est sans effet. L''expansion adaptative se règle dans Scène, indépendamment du Shifter.' = 'Apply: live transition. Positive = rotate left. Direct mode bypasses the Shifter. Adaptive expansion is controlled separately in Scene.'
    'Options avancées et état de validation.' = 'Advanced options and validation status.'
    'Formats / configuration Windows' = 'Formats / Windows configuration'
    'Le pilote négocie les formats pris en charge. 7.1 virtuel : 48 kHz. Le 24 bits et les autres fréquences dépendent du mode et du format accepté par Windows.' = 'The driver negotiates supported formats. Virtual 7.1: 48 kHz. 24-bit and other rates depend on the mode and format accepted by Windows.'
    'Périphériques audio' = 'Audio devices'
    'Temps réel' = 'Real-time processing'
    'APO : aucune mesure de durée disponible.' = 'APO: no timing measurement available.'
    'Réinitialiser mesures' = 'Reset measurements'
    'APO : en attente de nouvelles mesures.' = 'APO: waiting for new measurements.'
    'Lire le codec' = 'Read codec'
    'Copié dans le presse-papiers.' = 'Copied to clipboard.'
    'Diagnostic codec (lecture seule)' = 'Codec diagnostics (read-only)'
    'Diagnostic matériel' = 'Hardware diagnostics'
    'Lecture des niveaux du codec, sans changement de réglage.' = 'Read codec levels without changing settings.'
    'Lire le chemin de lecture' = 'Read playback path'
    'Lecture matérielle (aucune modification)' = 'Hardware readback (no changes)'
    'Relevé de configuration pendant la lecture. Ne mesure ni la tension analogique ni le gain de l''amplificateur.' = 'Read configuration during playback. Does not measure analog voltage or amplifier gain.'
    'Sortie casque (changement au prochain démarrage du flux)' = 'Headphone output (applies when audio stream is reopened)'
    'Casque façade (connecteur avant)' = 'Front-panel headphones'
    'Casque arrière (amplificateur arrière)' = 'Rear headphones (rear amplifier)'
    'Appliquer en volume Windows bas. Matériel et DSP à chaud (lab).' = 'Apply with low Windows volume. Live hardware/DSP settings (lab).'
    'Codec : non vérifié.' = 'Codec: not verified.'
    'DSP : non vérifié.' = 'DSP: not verified.'
    'Casque : volume Windows bas avant de modifier le gain. Sans limiteur, risque d''écrêtage.' = 'Headphones: lower Windows volume before changing gain. Disabling the limiter risks clipping.'
    'DSP : confirmé par un flux traité, transition terminée.' = 'DSP: confirmed by processed stream; transition completed.'
    'DSP : publié, non confirmé (jouer un son puis réappliquer).' = 'DSP: published, unconfirmed (play audio and apply again).'
    'Appliquer' = 'Apply'
    'Fermer' = 'Close'
    'DSP : profil EQ non appliqué : ' = 'DSP: EQ preset not applied: '
    'DSP : publication en cours.' = 'DSP: publishing settings.'
    'Codec : commande en cours.' = 'Codec: applying settings.'
    'Événement de confirmation déjà présent.' = 'Acknowledgment event already exists.'
    'Appliquer le DSP' = 'Apply DSP'
    'DSP : publié, confirmation indisponible.' = 'DSP: published, acknowledgment unavailable.'
    'DSP : publié, en attente d''un flux traité.' = 'DSP: published, waiting for processed stream.'
    'DSP : échec de publication : ' = 'DSP: publication failed: '
    ' Sauvegarde legacy incomplète.' = ' Legacy settings backup incomplete.'
    'Codec confirmé : DAC A/B {0:X2}/{1:X2}, PGA A/B {2:X2}/{3:X2}.' = 'Codec confirmed: DAC A/B {0:X2}/{1:X2}, PGA A/B {2:X2}/{3:X2}.'
    ' Sauvegarde incomplète.' = ' Settings backup incomplete.'
    'Codec : non confirmé : ' = 'Codec: not confirmed: '
    'Entrée micro confirmée : ' = 'Microphone input confirmed: '
    'Entrée micro non confirmée. Fermez les applications de capture et réessayez : ' = 'Microphone input not confirmed. Close capture applications and retry: '
    ' Sortie casque demandée : redémarrer Windows à volume faible.' = ' Headphone output requested: reboot Windows at low volume.'
    ' Sortie casque non confirmée : ' = ' Headphone output not confirmed: '
    'Télémétrie APO indisponible : ' = 'APO telemetry unavailable: '
    'Mesure Windows indisponible : ' = 'Windows metering unavailable: '
    'APO : maximum {0} µs ; {1:0.0} % de la durée du bloc.' = 'APO: maximum {0} µs; {1:0.0}% of block duration.'
    'Dépassement observé : {0} ; erreur DSP : {1}.' = 'Budget exceeded: {0}; DSP error: {1}.'
    'oui' = 'yes'
    'non' = 'no'
    'Mesures : ' = 'Metering: '
    'Réécoute en cours...' = 'Replaying...'
    'Réécoute terminée.' = 'Replay completed.'
    'Signal absent ou très faible : ' = 'No signal or very low signal: '
    'Test non concluant (' = 'Test inconclusive ('
    'Test terminé.' = 'Test completed.'
    'Codec actuel : DAC A/B {0:X2}/{1:X2}, PGA A/B {2:X2}/{3:X2}.' = 'Current codec: DAC A/B {0:X2}/{1:X2}, PGA A/B {2:X2}/{3:X2}.'
    'Lecture codec indisponible : ' = 'Codec readback unavailable: '
    'H3 - Sujet humain 03 (SADIE II)' = 'H3 - Human subject 03 (SADIE II)'
    'H4 - Sujet humain 04 (SADIE II)' = 'H4 - Human subject 04 (SADIE II)'
}
function T([string]$text) {
    if ($script:uiEnglish -and $script:en.ContainsKey($text)) { return [string]$script:en[$text] }
    return $text
}
# DGX_LOCALIZATION_END
$uiRegistry = 'HKEY_CURRENT_USER\Software\code34\XonarDgxRust'
$defaultLanguage = if ([Globalization.CultureInfo]::CurrentUICulture.TwoLetterISOLanguageName -eq 'fr') { 0 } else { 1 }
$script:uiEnglish = ([Microsoft.Win32.Registry]::GetValue($uiRegistry,'UiLanguage',$defaultLanguage) -eq 1)

# Restrained, high-contrast palette. Native controls remain keyboard accessible.
$bg = [Drawing.ColorTranslator]::FromHtml('#16191C')
$nav = [Drawing.ColorTranslator]::FromHtml('#202428')
$surface = [Drawing.ColorTranslator]::FromHtml('#292E33')
$fg = [Drawing.ColorTranslator]::FromHtml('#E8ECEF')
$muted = [Drawing.ColorTranslator]::FromHtml('#B0BAC1')
$accent = [Drawing.ColorTranslator]::FromHtml('#8BC7BC')
$form = New-Object Windows.Forms.Form
$form.Text = 'Xonar DGX | Audio Control'
$form.StartPosition = 'CenterScreen'
$form.ClientSize = New-Object Drawing.Size(900,732)
$form.AutoScaleMode = 'Dpi'
$form.FormBorderStyle = 'FixedDialog'
$form.MaximizeBox = $false
$form.BackColor = $bg
$form.ForeColor = $fg
$form.Font = New-Object Drawing.Font('Segoe UI',10)
function Add-Label($caption,$x,$y,$w,$h,$size=10,$color=$fg) {
    $l = New-Object Windows.Forms.Label
    $l.Text = T $caption
    $l.ForeColor = $color
    $l.Font = New-Object Drawing.Font('Segoe UI',$size)
    $l.Location = New-Object Drawing.Point($x,$y)
    $l.Size = New-Object Drawing.Size($w,$h)
    $page.Controls.Add($l)
    return $l
}
function Add-Button($caption,$x,$y,$w,$h=36) {
    $b = New-Object Windows.Forms.Button
    $b.Text = T $caption
    $b.Location = New-Object Drawing.Point($x,$y)
    $b.Size = New-Object Drawing.Size($w,$h)
    $b.FlatStyle = 'Flat'
    $b.FlatAppearance.BorderSize = 0
    $b.BackColor = $surface
    $b.ForeColor = $fg
    $page.Controls.Add($b)
    return $b
}
function Add-Combo($x,$y,$w) {
    $c = New-Object Windows.Forms.ComboBox
    $c.DropDownStyle = 'DropDownList'
    $c.FlatStyle = 'Flat'
    $c.BackColor = $surface
    $c.ForeColor = $fg
    $c.Location = New-Object Drawing.Point($x,$y)
    $c.Size = New-Object Drawing.Size($w,30)
    $page.Controls.Add($c)
    return $c
}
function Add-Track($x,$y,$w,$h,$min,$max,$value,$step) {
    $t = New-Object DgxPreciseTrackBar
    $t.Location = New-Object Drawing.Point($x,$y)
    $t.Size = New-Object Drawing.Size($w,$h)
    $t.BackColor = $bg
    $t.Minimum = $min
    $t.Maximum = $max
    $t.TickFrequency = $step
    $t.SmallChange = 1
    $t.Value = $value
    $page.Controls.Add($t)
    return $t
}
$sidebar = New-Object Windows.Forms.Panel
$sidebar.Location = New-Object Drawing.Point(0,0)
$sidebar.Size = New-Object Drawing.Size(174,732)
$sidebar.BackColor = $nav
$form.Controls.Add($sidebar)
$page = $sidebar
[void](Add-Label 'XONAR' 20 24 135 30 19 $fg)
[void](Add-Label 'DGX / RUST' 22 58 135 22 10 $accent)
[void](Add-Label 'AUDIO CONTROL' 22 84 135 22 9 $muted)
$pages = @{}
$buttons = @{}
$names = @('Écoute','Égaliseur','Microphone','Scène','Enceintes','Système','Casque')
for ($i=0; $i -lt $names.Count; $i++) {
    $name = $names[$i]
    $b = Add-Button $name 12 (140+48*$i) 150 40
    $b.TextAlign = 'MiddleLeft'
    $b.Padding = New-Object Windows.Forms.Padding(10,0,0,0)
    $b.Tag = $name
    $buttons[$name] = $b
    $p = New-Object Windows.Forms.Panel
    $p.Location = New-Object Drawing.Point(174,0)
    $p.Size = New-Object Drawing.Size(726,640)
    $p.BackColor = $bg
    $p.Visible = $false
    $pages[$name] = $p
    $form.Controls.Add($p)
    $b.Add_Click({
        param($sender,$eventArgs)
        foreach ($n in $names) {
            $pages[$n].Visible = ($n -eq $sender.Tag)
            $buttons[$n].BackColor = if ($n -eq $sender.Tag) { $accent } else { $surface }
            $buttons[$n].ForeColor = if ($n -eq $sender.Tag) { $bg } else { $fg }
        }
    })
}
$page = $sidebar
[void](Add-Label 'Langue / Language' 20 492 145 24 10 $muted)
$language = Add-Combo 18 521 140
[void]$language.Items.AddRange([object[]]@('Français','English'))
$language.SelectedIndex = if ($script:uiEnglish) { 1 } else { 0 }
$languageHint=Add-Label '' 18 556 140 80 9 $muted
$language.Add_SelectedIndexChanged({
    try {
        [Microsoft.Win32.Registry]::SetValue($uiRegistry,'UiLanguage',[int]$language.SelectedIndex,[Microsoft.Win32.RegistryValueKind]::DWord)
        $languageHint.Text='Rouvrir le panneau / Reopen panel'
    } catch { $languageHint.Text=$_.Exception.Message }
})
[void](Add-Label ($env:DGX_CONTROL_VERSION + ' · LAB') 22 678 135 30 9 $muted)

$page = $pages['Écoute']
[void](Add-Label 'Écoute' 30 23 650 38 25)
[void](Add-Label 'Réglages essentiels de la sortie casque.' 32 67 650 25 10 $muted)
[void](Add-Label 'Mode de traitement' 32 110 650 25 12)
$processing = Add-Combo 32 140 654
[void]$processing.Items.AddRange([object[]]@(@('Surround / DSP (automatique)','Direct Hi-Fi (sans spatialisation)') | ForEach-Object { T $_ }))
$processing.SelectedIndex = $currentDirect
[void](Add-Label 'Direct : stéréo sans DSP ; les flux 5.1/7.1 sont mixés en stéréo sans filtre binaural.' 32 174 655 42 10 $muted)
[void](Add-Label 'Niveau casque · DAC CS4245' 32 230 650 25 12)
$modeBox = Add-Combo 32 260 654
[void]$modeBox.Items.AddRange([object[]]@(@('Réglage actuel (-4 dB)','VOIP (<32 ohms)','Pro-gaming (32-64 ohms)','Exciter : DAC 0 dB (ampli non vérifié)') | ForEach-Object { T $_ }))
$modeBox.SelectedIndex = $currentMode
$applyHeadphone = Add-Button $(if ($script:uiEnglish) {'Apply hardware levels'} else {'Appliquer les niveaux matériels'}) 407 292 280 26
$applyHeadphone.Add_Click({ Apply-HardwareLevels; Update-Notice })
[void](Add-Label 'Gain DSP facultatif (0 dB recommandé)' 32 322 460 25 12)
$display = Add-Label ("+" + $current + " dB") 590 318 96 30 16 $accent
$slider = Add-Track 28 355 658 52 0 24 $current 3
$slider.Add_ValueChanged({ $display.Text = '+' + $slider.Value + ' dB' })
[void](Add-Label 'Balance DAC (atténuation uniquement)' 32 418 480 25 11)
$balanceDisplay = Add-Label '' 525 418 165 25 10 $accent
$balance = Add-Track 28 450 658 45 0 48 $currentBalance 12
function Balance-Text {
    $v = ($balance.Value-24)/2
    if ($v -eq 0) { $balanceDisplay.Text = (T 'Centre') }
    elseif ($v -lt 0) { $balanceDisplay.Text = ((T 'Droite : {0} dB') -f $v) }
    else { $balanceDisplay.Text = ((T 'Gauche : -{0} dB') -f $v) }
}
Balance-Text
$balance.Add_ValueChanged({ Balance-Text })
function Add-Meter([int]$kind,$x,$y,$w,$h) {
    $meter = New-Object DgxMeterDisplay($kind)
    $meter.English = $script:uiEnglish
    $meter.Location = New-Object Drawing.Point($x,$y)
    $meter.Size = New-Object Drawing.Size($w,$h)
    $page.Controls.Add($meter)
    $meter
}
$limiterCheck = New-Object Windows.Forms.CheckBox
$limiterCheck.Text = (T 'Limiteur dynamique (désactiver pour comparaison à faible gain)')
$limiterCheck.Location = New-Object Drawing.Point(32,495)
$limiterCheck.Size = New-Object Drawing.Size(655,26)
$limiterCheck.Checked = (($currentScene -shr 60) -band 1) -eq 0
$page.Controls.Add($limiterCheck)
$outputMeter = Add-Meter 0 32 523 655 110
function Update-DirectUi {
    $slider.Enabled = ($processing.SelectedIndex -eq 0)
    $limiterCheck.Enabled = ($processing.SelectedIndex -eq 0)
}
$processing.Add_SelectedIndexChanged({ Update-DirectUi })
Update-DirectUi

$page = $pages['Égaliseur']
[void](Add-Label 'Égaliseur' 30 23 650 38 25)
[void](Add-Label '10 bandes · presets modérés · niveau préservé avec limiteur.' 32 67 650 25 10 $muted)
# Independent octave-band listening profiles; see docs/EQ-PROFILES.md.
$script:eqProfiles = [ordered]@{
    'Neutre' = @(0,0,0,0,0,0,0,0,0,0)
    'Précision' = @(0,0,-1,-2,-1,0,1,2,1,0)
    'Naturel' = @(1,1,0,-1,0,0,0,1,0,0)
    'Rock' = @(2,2,0,-1,-1,0,1,2,1,0)
    'Jazz' = @(1,2,1,0,-1,0,1,1,0,0)
    'Techno' = @(3,2,1,-1,-2,-1,0,1,1,0)
    'Rap / Hip-hop' = @(3,2,1,-1,-1,0,1,1,0,0)
    'Drum and Bass' = @(4,3,0,-2,-1,0,1,2,1,0)
    'Pop' = @(0,1,0,0,-1,0,1,2,1,0)
    'Classique' = @(0,0,0,0,0,0,0,1,0,0)
    'Voix' = @(-3,-2,-1,-1,0,1,2,2,0,-1)
    'Jeux' = @(-2,-1,-1,-1,0,1,2,2,1,0)
    'Basses profondes' = @(4,3,1,0,-1,0,0,0,0,0)
    'Acoustique' = @(0,1,0,-1,-1,0,1,2,1,0)
    'Douceur' = @(1,1,0,0,0,0,-1,-2,-2,-1)
    'Écoute en V' = @(3,2,0,-1,-2,-1,0,1,2,1)
}

[void](Add-Label 'Profil musical' 32 114 200 27 12)
$script:eqPresets = Add-Combo 240 110 446
$script:eqNames = @($script:eqProfiles.Keys)
foreach ($name in $script:eqNames) { [void]$script:eqPresets.Items.Add((T ([string]$name))) }
[void]$script:eqPresets.Items.Add((T 'Personnalisé'))
$freq = @('31.5','63','125','250','500','1k','2k','4k','8k','16k')
$script:eqSliders = @()
$script:eqLabels = @()
$script:eqLoadingPreset = $false
for ($i=0; $i -lt 10; $i++) {
    $x = 30 + 66*$i
    [void](Add-Label $freq[$i] $x 170 62 25)
    $t = Add-Track ($x+6) 202 45 186 -12 12 $currentBands[$i] 6
    $t.Orientation = 'Vertical'
    $t.Size = New-Object Drawing.Size(45,186)
    $t.Tag = $i
    $v = Add-Label ("$($currentBands[$i]) dB") $x 395 64 25 10 $accent
    $script:eqSliders += $t
    $script:eqLabels += $v
    $t.Add_ValueChanged({
        param($sender,$eventArgs)
        $script:eqLabels[[int]$sender.Tag].Text = "$($sender.Value) dB"
        if (-not $script:eqLoadingPreset) { $script:eqPresets.SelectedIndex = $script:eqNames.Count }
    })
}
function Set-EqPreset([int]$index) {
    if ($index -lt 0 -or $index -ge $script:eqNames.Count) { return }
    $name = [string]$script:eqNames[$index]
    [int[]]$target = $script:eqProfiles[$name]
    if ($target.Length -ne 10) { throw (T 'Profil EQ invalide.') }
    $script:eqLoadingPreset = $true
    try {
        $script:eqPresets.SelectedIndex = $index
        for ($j=0; $j -lt 10; $j++) {
            $script:eqSliders[$j].Value = $target[$j]
            $script:eqLabels[$j].Text = "$($target[$j]) dB"
            $script:eqSliders[$j].Invalidate()
        }
        $actual = @($script:eqSliders | ForEach-Object { $_.Value })
        if (($actual -join ',') -ne ($target -join ',')) { throw (T 'Profil EQ non chargé.') }
    } finally { $script:eqLoadingPreset = $false }
}
$script:eqPresets.SelectedIndex = $script:eqNames.Count
for ($j=0; $j -lt $script:eqNames.Count; $j++) {
    $name = [string]$script:eqNames[$j]
    if (($script:eqProfiles[$name] -join ',') -eq ($currentBands -join ',')) {
        $script:eqPresets.SelectedIndex = $j; break
    }
}
$script:eqPresets.Add_SelectedIndexChanged({
    param($sender,$eventArgs)
    if (-not $script:eqLoadingPreset) { Set-EqPreset ([int]$sender.SelectedIndex) }
})
$flat = Add-Button 'Réinitialiser' 32 446 144
$flat.Add_Click({
    Set-EqPreset 0
    $script:listeningSelect.SelectedIndex = 0
})
[void](Add-Label '±12 dB · marge fixe seulement sans limiteur ; Direct contourne l''EQ.' 190 452 496 35 10 $muted)

# Listening profiles stage a bounded EQ and reflection preference.
# Never set DirectStereo, HRTF strength/type, Room, adaptation, or channel routing.
$script:listeningProfiles = [ordered]@{
    'Reference Studio' = @{ Bands = @(0,0,0,0,0,0,0,0,0,0); Precision = $true; Fr = 'Équilibre neutre. Réduit les réflexions tardives si une pièce est active.'; En = 'Neutral balance. Reduces late reflections when room effects are active.' }
    'High-End Hi-Fi'   = @{ Bands = @(0,1,0,0,-1,0,0,1,0,0); Precision = $false; Fr = 'Un peu plus de grave et de clarté. Réflexions normales si une pièce est active.'; En = 'A little more bass and clarity. Standard reflections if a room is active.' }
    'Analog Luxury'   = @{ Bands = @(1,1,0,0,0,0,0,-1,-1,0); Precision = $false; Fr = 'Grave doux et aigu légèrement atténué. Pas d''harmoniques ajoutées.'; En = 'Gentle bass and slightly softer treble. No added harmonics.' }
}
function Get-ListeningProfileIndex([int[]]$bands, [uint64]$scene) {
    if ($bands.Length -ne 10) { return 0 }
    $precision = (($scene -shr 61) -band 1) -ne 0
    $n = 0
    foreach ($name in $script:listeningProfiles.Keys) {
        $n++
        $spec = $script:listeningProfiles[$name]
        if ($spec.Precision -eq $precision -and ($spec.Bands -join ',') -eq ($bands -join ',')) { return $n }
    }
    return 0
}
[void](Add-Label 'Restitution / Listening' 32 502 200 27 12)
$script:listeningSelect = Add-Combo 240 498 446
[void]$script:listeningSelect.Items.Add((T 'Personnalisé'))
foreach ($profileName in $script:listeningProfiles.Keys) {
    [void]$script:listeningSelect.Items.Add([string]$profileName)
}
$script:listeningSelect.SelectedIndex = Get-ListeningProfileIndex $currentBands ([uint64]$currentScene)
$script:listeningHint = Add-Label '' 32 537 655 55 10 $muted
function Update-ListeningHint {
    $index = [int]$script:listeningSelect.SelectedIndex
    if ($index -gt 0) {
        $profileName = @($script:listeningProfiles.Keys)[$index-1]
        $spec = $script:listeningProfiles[$profileName]
        $text = if ($script:uiEnglish) { $spec.En } else { $spec.Fr }
    } else {
        $text = if ($script:uiEnglish) { 'Custom listening settings. Spatial mode is independent.' } else { 'Réglages personnalisés. La spatialisation reste indépendante.' }
    }
    $script:listeningHint.Text = $text
}
Update-ListeningHint
function Stage-ListeningProfile([int]$index) {
    if ($index -lt 1 -or $index -gt $script:listeningProfiles.Count) { return }
    $profileName = @($script:listeningProfiles.Keys)[$index-1]
    $targetProfile = $script:listeningProfiles[$profileName]
    [int[]]$target = $targetProfile.Bands
    if ($target.Length -ne 10 -or @($target | Where-Object { [Math]::Abs($_) -gt 3 }).Count -ne 0) {
        throw 'Invalid listening profile'
    }
    # The existing Apply handler reads all these controls into one 80-byte payload.
    # No read/write to the registry and no codec operation in this handler.
    $script:eqLoadingPreset = $true
    try {
        $script:eqPresets.SelectedIndex = $script:eqNames.Count
        for ($j=0; $j -lt 10; $j++) { $script:eqSliders[$j].Value = $target[$j] }
        if ($null -ne $precisionRoom) { $precisionRoom.Checked = $targetProfile.Precision }
    } finally { $script:eqLoadingPreset = $false }
}
$script:listeningSelect.Add_SelectedIndexChanged({
    param($sender,$eventArgs)
    Stage-ListeningProfile ([int]$sender.SelectedIndex)
    Update-ListeningHint
})
foreach ($bandControl in $script:eqSliders) {
    $bandControl.Add_ValueChanged({
        if (-not $script:eqLoadingPreset) { $script:listeningSelect.SelectedIndex = 0 }
    })
}
$script:eqPresets.Add_SelectedIndexChanged({
    if (-not $script:eqLoadingPreset) { $script:listeningSelect.SelectedIndex = 0 }
})
$applyDsp = Add-Button 'Appliquer le DSP' 32 596 182
$applyDsp.Add_Click({ [void](Publish-DgxDsp); Update-Notice })
$dspOnlyHint = if ($script:uiEnglish) { 'Publishes DSP controls only. Does not change the headphone amp, microphone or hardware routing.' } else { 'Publie uniquement les réglages DSP. Ne touche ni à l''ampli casque, ni au micro, ni au routage matériel.' }
[void](Add-Label $dspOnlyHint 228 591 460 44 10 $muted)

$page = $pages['Microphone']
[void](Add-Label 'Microphone' 30 23 650 38 25)
[void](Add-Label 'Entrée physique' 32 67 200 25 11)
$micSource = New-Object Windows.Forms.ComboBox
$micSource.Location = New-Object Drawing.Point(250,64)
$micSource.Size = New-Object Drawing.Size(437,28)
$micSource.DropDownStyle = 'DropDownList'
[void]$micSource.Items.AddRange(@(@('Micro arrière','Micro façade') | ForEach-Object { T $_ }))
try { $currentMicSource = [DgxCodecControl]::ReadMicSource($devices[0].InstanceId) }
catch { Write-Warning ((T 'Entrée micro non confirmée : ') + $_.Exception.Message) }
$micSource.SelectedIndex = $currentMicSource
$page.Controls.Add($micSource)
[void](Add-Label 'Gain matériel de capture · PGA CS4245' 32 110 500 25 12)
$micDisplay = Add-Label ("{0:+0.0;-0.0;0.0} dB" -f (($currentMic-24)/2)) 550 105 136 32 16 $accent
$mic = Add-Track 28 142 658 50 0 48 $currentMic 12
$mic.Add_ValueChanged({ $micDisplay.Text = "{0:+0.0;-0.0;0.0} dB" -f (($mic.Value-24)/2) })
[void](Add-Label '±12 dB par pas de 0,5 dB. Cliquez sur Appliquer avant le test.' 32 197 655 25 10 $muted)
$micMeter = Add-Meter 1 32 235 655 83
[void](Add-Label 'Volume du retour (logiciel, pas le gain de capture)' 32 323 655 24 11)
$returnLevel = Add-Track 28 350 658 45 0 100 50 25
[void](Add-Label 'Retour limité à -12 dB au maximum, sans normalisation.' 32 395 655 25 10 $muted)
$test = Add-Button 'Test + réécoute 5 s' 32 432 200
$monitor = Add-Button 'Écoute directe 30 s' 242 432 200
$stopMic = Add-Button 'Arrêter' 452 432 96
$stopMic.Enabled = $false
$inputSettings = Add-Button 'Entrées' 558 432 128
$inputSettings.Add_Click({ Start-Process -FilePath "$env:SystemRoot\System32\control.exe" -ArgumentList 'mmsys.cpl,,1' })
$micResult = Add-Label 'Test en mémoire vive. Casque uniquement ; baissez le volume Windows.' 32 482 655 100 10 $muted
$measureMic = Add-Button 'Mesurer capture 5 s' 32 590 200
[void](Add-Label 'Retour logiciel WASAPI, sans annulation d''écho ni sidetone matériel.' 242 595 445 34 9 $muted)
$script:micChild = $null
function Verified-Diagnostic {
    $exe = Join-Path ([IO.Path]::GetDirectoryName($env:DGX_INSTALLER_EXE)) 'diagnostics\DgxLive.exe'
    $own = Get-AuthenticodeSignature -LiteralPath $env:DGX_INSTALLER_EXE
    $sig = Get-AuthenticodeSignature -LiteralPath $exe
    if ($own.Status -ne 'Valid' -or $sig.Status -ne 'Valid' -or $own.SignerCertificate.Thumbprint -ne $sig.SignerCertificate.Thumbprint) { throw (T 'Signature du diagnostic non vérifiée.') }
    $exe
}
function Stop-Mic {
    if ($null -ne $script:micChild) { $script:micChild.Dispose(); $script:micChild = $null }
    $test.Enabled = $true; $monitor.Enabled = $true; $measureMic.Enabled = $true; $stopMic.Enabled = $false
    $returnLevel.Enabled = $true
}
function Start-Mic([bool]$live,[bool]$measureOnly=$false) {
    if ($null -ne $script:micChild) { return }
    if ($micSource.SelectedIndex -ne $currentMicSource) { $micResult.Text = (T 'Appliquez le changement d''entrée avant le test.'); return }
    $answer = [Windows.Forms.MessageBox]::Show($form,(T 'Utilisez uniquement un casque, volume Windows bas. Le test ouvre le micro. Aucun fichier audio ne sera écrit.'),(T 'Retour micro'),'OKCancel','Warning')
    if ($answer -ne 'OK') { return }
    try {
        $exe = Verified-Diagnostic
        $arg = if ($measureOnly) { "--test-mic" } elseif ($live) { "--monitor-mic $($returnLevel.Value) $PID" } else { "--replay-mic $($returnLevel.Value)" }
        $script:micChild = New-Object DgxChild($exe,$arg)
        $test.Enabled = $false; $monitor.Enabled = $false; $measureMic.Enabled = $false; $stopMic.Enabled = $true; $returnLevel.Enabled = $false
        $micResult.Text = if ($measureOnly) { (T 'Mesure du signal de capture pendant cinq secondes, sans retour.') } elseif ($live) { (T 'Retour logiciel actif (30 s maximum). Parlez normalement.') } else { (T 'Parlez pendant cinq secondes ; réécoute automatique ensuite.') }
    } catch { Stop-Mic; $micResult.Text = $_.Exception.Message }
}
$test.Add_Click({ Start-Mic $false })
$measureMic.Add_Click({ Start-Mic $false $true })
$monitor.Add_Click({ Start-Mic $true })
$stopMic.Add_Click({ Stop-Mic; $micResult.Text = (T 'Retour arrêté.') })

$page = $pages['Scène']
[void](Add-Label 'Scène sonore' 30 23 650 38 25)
[void](Add-Label 'Spatialisation HRTF stéréo, 5.1 et 7.1.' 32 67 655 30 10 $muted)
[void](Add-Label 'Spatialisation' 32 110 480 25 12)
$spatialDisplay = Add-Label ($currentSpatial.ToString() + ' %') 550 105 136 32 16 $accent
$spatial = Add-Track 28 142 658 52 0 100 $currentSpatial 25
$spatial.Add_ValueChanged({ $spatialDisplay.Text = $spatial.Value.ToString() + ' %' })
[void](Add-Label '100 % : HRTF. 0 % : mixage sans HRTF. La pièce reste indépendante. Direct ignore les deux.' 32 204 655 46 10 $muted)
[void](Add-Label 'Acoustique de pièce (modèle indépendant)' 32 259 650 26 12)
$roomBox = Add-Combo 32 289 655
[void]$roomBox.Items.AddRange([object[]]@(@('Sans pièce','Petite pièce amortie','Pièce moyenne','Grande pièce') | ForEach-Object { T $_ }))
$roomBox.SelectedIndex = [int](($currentScene -shr 58) -band 3)
$precisionRoom = New-Object Windows.Forms.CheckBox
$precisionRoom.Text = (T 'Précision : réduire les réflexions tardives')
$precisionRoom.Location = New-Object Drawing.Point(32,326)
$precisionRoom.Size = New-Object Drawing.Size(655,26)
$precisionRoom.Checked = (($currentScene -shr 61) -band 1) -ne 0
$page.Controls.Add($precisionRoom)
$precisionRoom.Add_CheckedChanged({
    if (-not $script:eqLoadingPreset) { $script:listeningSelect.SelectedIndex = 0 }
})
[void](Add-Label 'Profil anatomique HRTF (comparaison à chaud)' 32 355 445 25 10 $muted)
$guidedText = if ($script:uiEnglish) { 'Blind listening test' } else { 'Test à l''aveugle' }
$guided = Add-Button $guidedText 498 351 188 28
$guided.Add_Click({
    try {
        $base = [IO.Path]::GetDirectoryName($env:DGX_INSTALLER_EXE)
        if (-not $base) { throw 'Chemin du paquet introuvable / package directory missing' }
        $test = Join-Path $base 'diagnostics\DgxHrtfTest.html'
        if (-not (Test-Path -LiteralPath $test -PathType Leaf)) {
            throw 'Test absent du dossier diagnostics / test file missing from diagnostics'
        }
        Start-Process -FilePath $test
    } catch {
        [void][Windows.Forms.MessageBox]::Show($form,$_.Exception.Message,$guidedText,'OK','Information')
    }
})
$hrtfProfile = Add-Combo 32 382 655
[void]$hrtfProfile.Items.AddRange([object[]]@(@('D1 - Neumann KU100','D2 - KEMAR','H3 - Sujet humain 03 (SADIE II)','H4 - Sujet humain 04 (SADIE II)') | ForEach-Object { T $_ }))
$hrtfProfile.SelectedIndex = [int](($currentScene -shr 62) -band 3)
$sceneExpand = New-Object Windows.Forms.CheckBox
$sceneExpand.Text = if ($script:uiEnglish) {'Adaptive stereo-to-7.1 expansion'} else {'Expansion adaptative stéréo vers 7.1'}
$sceneExpand.Location = New-Object Drawing.Point(32,420)
$sceneExpand.Size = New-Object Drawing.Size(655,26)
$sceneExpand.Checked = (($currentScene -shr 57) -band 1) -ne 0
$page.Controls.Add($sceneExpand)
$sceneMeter = Add-Meter 2 32 450 655 173

$page = $pages['Enceintes']
[void](Add-Label 'Enceintes virtuelles' 30 23 650 38 25)
[void](Add-Label 'Déplacement des canaux avant HRTF · indépendant de Dolby.' 32 67 655 30 10 $muted)
$sceneEnable = New-Object Windows.Forms.CheckBox
$sceneEnable.Text = (T 'Activer le Virtual Speaker Shifter')
$sceneEnable.Location = New-Object Drawing.Point(32,108)
$sceneEnable.Size = New-Object Drawing.Size(650,30)
$sceneEnable.Checked = (($currentScene -shr 56) -band 1) -ne 0
$page.Controls.Add($sceneEnable)
[void](Add-Label 'Canal à déplacer' 32 191 650 26 12)
$sceneSpeaker = Add-Combo 32 222 655
[void]$sceneSpeaker.Items.AddRange([object[]]@(@('Avant gauche (FL)','Avant droite (FR)','Centre (FC)','Caisson (LFE)','Arrière gauche (BL)','Arrière droite (BR)','Latéral gauche (SL)','Latéral droite (SR)') | ForEach-Object { T $_ }))
$script:sceneAngles = [int[]]::new(8)
$script:sceneDistances = [int[]]::new(8)
for ($i=0; $i -lt 8; $i++) {
    $record = ($currentScene -shr (7*$i)) -band 127
    $script:sceneAngles[$i] = [int]($record -band 31)
    $script:sceneDistances[$i] = [int]($record -shr 5)
}
[void](Add-Label 'Décalage angulaire (par pas de 15°)' 32 273 500 26 12)
$angleLabel = Add-Label '0°' 550 269 136 32 16 $accent
$sceneAngle = Add-Track 28 305 658 50 -12 11 0 3
[void](Add-Label 'Distance relative · atténuation par canal' 32 360 500 26 12)
$distanceLabel = Add-Label '0 dB' 550 356 136 32 16 $accent
$sceneDistance = Add-Track 28 392 658 50 0 3 0 1
$script:sceneLoading = $false
function Update-SceneEditor {
    $i = $sceneSpeaker.SelectedIndex
    if ($i -lt 0) { return }
    $script:sceneLoading = $true
    try {
        $code = $script:sceneAngles[$i]
        $sceneAngle.Value = if ($code -ge 12) { $code - 24 } else { $code }
        $sceneAngle.Enabled = $i -ne 3
        $sceneDistance.Value = $script:sceneDistances[$i]
        $angleLabel.Text = ('{0:+0;-0;0}°' -f ($sceneAngle.Value*15))
        $distanceLabel.Text = ('{0} dB' -f (-3*$sceneDistance.Value))
    } finally { $script:sceneLoading = $false }
}
$sceneSpeaker.Add_SelectedIndexChanged({ Update-SceneEditor })
$sceneAngle.Add_ValueChanged({
    if (-not $script:sceneLoading -and $sceneSpeaker.SelectedIndex -ge 0 -and $sceneSpeaker.SelectedIndex -ne 3) {
        $script:sceneAngles[$sceneSpeaker.SelectedIndex] = ($sceneAngle.Value+24)%24
    }
    $angleLabel.Text = ('{0:+0;-0;0}°' -f ($sceneAngle.Value*15))
})
$sceneDistance.Add_ValueChanged({
    if (-not $script:sceneLoading -and $sceneSpeaker.SelectedIndex -ge 0) {
        $script:sceneDistances[$sceneSpeaker.SelectedIndex] = $sceneDistance.Value
    }
    $distanceLabel.Text = ('{0} dB' -f (-3*$sceneDistance.Value))
})
$sceneSpeaker.SelectedIndex = 0
$rotateLeft = Add-Button 'Rotation +15°' 32 458 205
$rotateRight = Add-Button 'Rotation -15°' 247 458 205
$resetScene = Add-Button 'Réinitialiser' 462 458 225
$rotateLeft.Add_Click({
    for ($i=0; $i -lt 8; $i++) { if ($i -ne 3) { $script:sceneAngles[$i] = ($script:sceneAngles[$i]+1)%24 } }
    Update-SceneEditor
})
$rotateRight.Add_Click({
    for ($i=0; $i -lt 8; $i++) { if ($i -ne 3) { $script:sceneAngles[$i] = ($script:sceneAngles[$i]+23)%24 } }
    Update-SceneEditor
})
$resetScene.Add_Click({
    $script:sceneAngles = [int[]]::new(8)
    $script:sceneDistances = [int[]]::new(8)
    Update-SceneEditor
})
function Get-SceneWord {
    $word = [uint64]0
    for ($i=0; $i -lt 8; $i++) {
        $record = [uint64]($script:sceneAngles[$i] -bor ($script:sceneDistances[$i] -shl 5))
        $word = $word -bor ($record -shl (7*$i))
    }
    if ($sceneEnable.Checked) { $word = $word -bor ([uint64]1 -shl 56) }
    if ($sceneExpand.Checked) { $word = $word -bor ([uint64]1 -shl 57) }
    $word = $word -bor ([uint64]$roomBox.SelectedIndex -shl 58)
    if (-not $limiterCheck.Checked) { $word = $word -bor ([uint64]1 -shl 60) }
    if ($precisionRoom.Checked) { $word = $word -bor ([uint64]1 -shl 61) }
    $word = $word -bor ([uint64]$hrtfProfile.SelectedIndex -shl 62)
    if (-not (Test-SceneWord $word)) { throw (T 'Configuration des enceintes invalide.') }
    return [uint64]$word
}
[void](Add-Label 'Appliquer : transition à chaud. Positif = rotation vers la gauche. En mode Direct, le Shifter est sans effet. L''expansion adaptative se règle dans Scène, indépendamment du Shifter.' 32 505 655 47 10 $muted)
$expansionTitle=if ($script:uiEnglish) {'Expansion policy (next audio graph)'} else {'Mode expansion (prochaine chaîne audio)'}
[void](Add-Label $expansionTitle 32 554 655 23 10 $muted)
$expansionPolicy=Add-Combo 32 582 455
$expansionChoices=if ($script:uiEnglish) { @('Strict stereo / bass protected','Adaptive 0.1.25 / full band') } else { @('Stéréo stricte / graves protégés','Adaptative 0.1.25 / pleine bande') }
[void]$expansionPolicy.Items.AddRange([object[]]$expansionChoices)
$expansionPolicy.SelectedIndex=$currentExpansionPolicy
$expansionSave=Add-Button $(if ($script:uiEnglish) {'Save'} else {'Enregistrer'}) 498 581 188 32
$expansionSave.Add_Click({
    try {
        $value=[int]$expansionPolicy.SelectedIndex
        if ($value -notin 0,1) {throw 'Invalid expansion policy'}
        $saveKey=$root.CreateSubKey($keyName)
        try {$saveKey.SetValue('ExpansionPolicyV1',$value,[Microsoft.Win32.RegistryValueKind]::DWord)}
        finally {$saveKey.Dispose()}
        $script:dspStatus=if ($script:uiEnglish) {'Expansion policy saved. Reopen audio applications or reboot.'} else {'Mode expansion enregistré. Relancer les applications audio ou redémarrer.'}
    } catch {$script:dspStatus=$_.Exception.Message}
    Update-Notice
})

$page = $pages['Casque']
[void](Add-Label 'Correction du casque / Headphone correction' 30 23 650 38 23)
[void](Add-Label 'Modèle / Model' 32 91 200 30 12)
$headphoneModel = Add-Combo 240 86 446
[void]$headphoneModel.Items.AddRange([object[]]@((T 'Désactivé'),'HyperX Cloud Alpha (3.5 mm)'))
$headphoneModel.SelectedIndex = ($currentHeadphoneCorrection -band 255)
[void](Add-Label 'Intensité / Strength' 32 149 200 30 12)
$correctionAmount = Add-Track 240 140 400 48 0 100 50 25
if ($currentHeadphoneCorrection -ne 0) { $correctionAmount.Value = ($currentHeadphoneCorrection -shr 8) }
$correctionLabel = Add-Label ($correctionAmount.Value.ToString() + ' %') 646 149 60 30 12
$correctionAmount.Add_ValueChanged({ $correctionLabel.Text = $correctionAmount.Value.ToString() + ' %' })
$correctionAbout = if ($script:uiEnglish) {
    'Tonal correction for wired Cloud Alpha only. At 0% or in Direct it is bypassed. Apply DSP and play audio for confirmation.'
} else {
    'Correction tonale du Cloud Alpha filaire uniquement. Inactive à 0 % ou en Direct. Appliquer le DSP puis lire un son pour confirmation.'
}
[void](Add-Label $correctionAbout 32 206 655 62 11 $muted)
$saveCorrection = Add-Button 'Appliquer DSP / Apply DSP' 32 278 215
$correctionNotice = Add-Label '' 32 329 655 88 11 $accent
$saveCorrection.Add_Click({ [void](Publish-DgxDsp); Update-Notice })
# DGX_DIRECTIONAL_ROOM_BEGIN
function Get-DirectionalRoomOptions {
    if ($script:uiEnglish) { 'Wide room'; 'Directional · subtle'; 'Directional · stronger'; 'Balanced room' }
    else { 'Pièce élargie'; 'Directionnelle · discrète'; 'Directionnelle · renforcée'; 'Pièce équilibrée' }
}
function Set-DirectionalRoomPreference($registryRoot,$path,[int]$value) {
    if ($value -lt 0 -or $value -gt 3) { throw 'Invalid directional room selection' }
    $saveKey = $registryRoot.CreateSubKey($path)
    try { $saveKey.SetValue('DirectionalRoomV1',$value,[Microsoft.Win32.RegistryValueKind]::DWord) }
    finally { $saveKey.Dispose() }
}
# DGX_DIRECTIONAL_ROOM_END
$roomTitle = if ($script:uiEnglish) { 'Room depth (experimental)' } else { 'Profondeur de la pièce (expérimental)' }
[void](Add-Label $roomTitle 32 411 655 27 12)
$directionalChoice = Add-Combo 32 446 655
[void]$directionalChoice.Items.AddRange([object[]]@(Get-DirectionalRoomOptions))
$directionalChoice.SelectedIndex = $currentDirectionalRoom
$directionalAbout = if ($script:uiEnglish) {
    'Select a room in Scene. Directional options require spatial strength above 0%. Direct bypasses all room effects.'
} else {
    'Choisir une pièce dans Scène. Les options directionnelles exigent une spatialisation non nulle. Direct désactive les pièces.'
}
[void](Add-Label $directionalAbout 32 483 655 42 10 $muted)
$roomSaveText = if ($script:uiEnglish) { 'Apply DSP' } else { 'Appliquer le DSP' }
$roomSave = Add-Button $roomSaveText 32 530 240
$roomNotice = Add-Label '' 32 569 655 52 10 $accent
$roomSave.Add_Click({
    [void](Publish-DgxDsp)
    Update-Notice
})
$page = $pages['Système']
[void](Add-Label 'Système' 30 23 650 38 25)
[void](Add-Label 'Options avancées et état de validation.' 32 67 650 25 10 $muted)
[void](Add-Label 'Formats / configuration Windows' 32 114 650 26 12)
[void](Add-Label $(if ($script:uiEnglish) {'Recommended: 48 kHz / 24-bit. 96 kHz is optional, with no guaranteed audible improvement. Select the Windows endpoint format.'} else {'Conseillé : 48 kHz / 24 bits. 96 kHz en option, sans amélioration audible garantie. Choisir le format du périphérique Windows.'}) 32 147 654 62 10 $muted)
$sound = Add-Button 'Périphériques audio' 32 226 208
$sound.Add_Click({ Start-Process -FilePath "$env:SystemRoot\System32\control.exe" -ArgumentList 'mmsys.cpl' })
[void](Add-Label 'Temps réel' 32 286 650 26 12)
$timingLabel = Add-Label 'APO : aucune mesure de durée disponible.' 32 318 654 58 10 $muted
$script:timingMax = 0
$script:timingRatio = 0
$script:timingOver = $false
$script:timingError = $false
$resetTiming = Add-Button 'Réinitialiser mesures' 320 384 272 32
$resetTiming.Add_Click({
    $script:timingMax = 0
    $script:timingRatio = 0
    $script:timingOver = $false
    $script:timingError = $false
    $timingLabel.Text = (T 'APO : en attente de nouvelles mesures.')
})
$diag = Add-Button 'Lire le codec' 32 384 218 32
$diag.Add_Click({
    try {
        $raw = [DgxCodecControl]::Read($devices[0].InstanceId)
        $report = ('DAC A/B {0:X2}/{1:X2} ; PGA A/B {2:X2}/{3:X2}' -f $raw[0],$raw[1],$raw[2],$raw[3])
        [Windows.Forms.Clipboard]::SetText($report)
        [void][Windows.Forms.MessageBox]::Show($form,$report + [Environment]::NewLine + (T 'Copié dans le presse-papiers.'),(T 'Diagnostic codec (lecture seule)'),'OK','Information')
    } catch { [void][Windows.Forms.MessageBox]::Show($form,$_.Exception.Message,(T 'Diagnostic matériel'),'OK','Error') }
})
[void](Add-Label 'Lecture des niveaux du codec, sans changement de réglage.' 32 423 654 44 10 $muted)
$pathDiag = Add-Button 'Lire le chemin de lecture' 32 474 272 32
$pathDiag.Add_Click({
    try {
        $raw = [DgxCodecControl]::ReadPlaybackPath($devices[0].InstanceId)
        $report = @(
            ('DAC A/B={0:X2}/{1:X2} PGA A/B={2:X2}/{3:X2}' -f $raw[4],$raw[5],$raw[6],$raw[7])
            ('DAC_CTRL1={0:X2} MCLK={1:X2} SIGNAL={2:X2} DAC_CTRL2={3:X2}' -f $raw[8],$raw[9],$raw[10],$raw[11])
            ('CHIP_ID={0:X2} POWER={1:X2} ADC_CTRL={2:X2} ANALOG_IN={3:X2}' -f $raw[12],$raw[13],$raw[14],$raw[15])
            ('GPIO_DATA={0:X4} GPIO_DIR={1:X4} ROUTE={2:X4} I2S={3:X4}' -f [BitConverter]::ToUInt16($raw,16),[BitConverter]::ToUInt16($raw,18),[BitConverter]::ToUInt16($raw,20),[BitConverter]::ToUInt16($raw,22))
            ('CHANNELS={0:X2} PLAY_FORMAT={1:X2} FUNCTION={2:X2} MISC={3:X2}' -f $raw[24],$raw[25],$raw[26],$raw[27])
            ('Requested mode={0} balance={1} mic={2} mic source={3}' -f $raw[28],$raw[29],$raw[30],$raw[31])
        ) -join [Environment]::NewLine
        [Windows.Forms.Clipboard]::SetText($report)
        [void][Windows.Forms.MessageBox]::Show($form,$report + [Environment]::NewLine + (T 'Copié dans le presse-papiers.'),(T 'Lecture matérielle (aucune modification)'),'OK','Information')
    } catch { [void][Windows.Forms.MessageBox]::Show($form,$_.Exception.Message,(T 'Diagnostic matériel'),'OK','Error') }
})
[void](Add-Label 'Relevé de configuration pendant la lecture. Ne mesure ni la tension analogique ni le gain de l''amplificateur.' 32 513 654 44 10 $muted)
[void](Add-Label 'Sortie casque (changement au prochain démarrage du flux)' 32 564 655 24 11)
$hpOutput = Add-Combo 32 591 655
[void]$hpOutput.Items.AddRange([object[]]@(@('Casque façade (connecteur avant)','Casque arrière (amplificateur arrière)') | ForEach-Object { T $_ }))
try { $currentHeadphoneOutput = [DgxCodecControl]::ReadHeadphoneOutput($devices[0].InstanceId) } catch { Write-Warning $_.Exception.Message }
$hpOutput.SelectedIndex = $currentHeadphoneOutput

$page = $form
$notice = Add-Label 'Appliquer en volume Windows bas. Matériel et DSP à chaud (lab).' 204 636 680 54 9 $muted
$script:codecStatus = (T 'Codec : non vérifié.')
$script:dspStatus = (T 'DSP : non vérifié.')
$script:dspAck = $null
$script:dspDeadline = [datetime]::MinValue
$script:pendingCorrectionText = ''
$script:pendingRoomText = ''
$ackTimer = New-Object Windows.Forms.Timer
$ackTimer.Interval = 100
function Update-Notice {
    $notice.Text = $script:codecStatus + [Environment]::NewLine + $script:dspStatus + [Environment]::NewLine + (T 'Casque : volume Windows bas avant de modifier le gain. Sans limiteur, risque d''écrêtage.')
}
function Close-DspAck {
    $ackTimer.Stop()
    if ($null -ne $script:dspAck) { $script:dspAck.Dispose(); $script:dspAck = $null }
}
$ackTimer.Add_Tick({
    if ($null -eq $script:dspAck) { Close-DspAck; return }
    if ($script:dspAck.WaitOne(0)) {
        $script:dspStatus = (T 'DSP : confirmé par un flux traité, transition terminée.')
        $correctionNotice.Text = $script:pendingCorrectionText
        $roomNotice.Text = $script:pendingRoomText
        Close-DspAck
    } elseif ([datetime]::UtcNow -ge $script:dspDeadline) {
        $script:dspStatus = (T 'DSP : publié, non confirmé (jouer un son puis réappliquer).')
        $correctionNotice.Text = $script:dspStatus
        $roomNotice.Text = $script:dspStatus
        Close-DspAck
    }
    Update-Notice
})
$apply = Add-Button $(if ($script:uiEnglish) {'Apply all'} else {'Tout appliquer'}) 604 690 142 34
$apply.BackColor = $accent
$apply.ForeColor = $bg
$close = Add-Button 'Fermer' 758 690 106 34
$close.Add_Click({ $form.Close() })
function Publish-DgxDsp {
    # Read the displayed slider values, not the preset a second time.
    # A preset is loaded only when selected, so manual edits are preserved.
    try {
        if ($script:eqSliders.Count -ne 10) { throw 'EQ controls unavailable' }
        foreach ($bandControl in $script:eqSliders) {
            if ($bandControl.Value -lt -12 -or $bandControl.Value -gt 12) {throw 'Invalid EQ gain'}
        }
    } catch {
        $script:dspStatus = (T 'DSP : profil EQ non appliqué : ') + $_.Exception.Message
        Update-Notice
        return 'invalid'
    }
    Close-DspAck
    $script:dspStatus = (T 'DSP : publication en cours.')
    $correctionNotice.Text = $script:dspStatus
    $roomNotice.Text = $script:dspStatus
    Update-Notice
    $notice.Refresh()
    $bandValues = [int[]]@($script:eqSliders | ForEach-Object { $_.Value })
    $token = [Guid]::NewGuid().ToByteArray()
    $ackAvailable = $false
    try {
        $hex = -join @($token | ForEach-Object { $_.ToString('x2') })
        $security = New-Object System.Security.AccessControl.EventWaitHandleSecurity
        $me = [Security.Principal.WindowsIdentity]::GetCurrent().User
        $security.AddAccessRule([Security.AccessControl.EventWaitHandleAccessRule]::new($me,[Security.AccessControl.EventWaitHandleRights]::FullControl,[Security.AccessControl.AccessControlType]::Allow))
        foreach ($sid in @('S-1-5-19','S-1-5-18')) {
            $identity = [Security.Principal.SecurityIdentifier]::new($sid)
            $security.AddAccessRule([Security.AccessControl.EventWaitHandleAccessRule]::new($identity,[Security.AccessControl.EventWaitHandleRights]::Modify,[Security.AccessControl.AccessControlType]::Allow))
        }
        $created = $false
        $script:dspAck = [Threading.EventWaitHandle]::new($false,[Threading.EventResetMode]::ManualReset,('Global\DgxDspAck-' + $hex),[ref]$created,$security)
        if (-not $created) { throw (T 'Événement de confirmation déjà présent.') }
        $ackAvailable = $true
    } catch { Close-DspAck }
    try {
        $write = $root.CreateSubKey($keyName)
        try {
            [int[]]$liveValues = @(4; $processing.SelectedIndex; $slider.Value; $bandValues)
            $liveBytes = [byte[]]::new(80)
            [Buffer]::BlockCopy($liveValues,0,$liveBytes,0,52)
            if ($ackAvailable) { [Buffer]::BlockCopy($token,0,$liveBytes,52,16) }
            [Buffer]::BlockCopy([BitConverter]::GetBytes([int]$spatial.Value),0,$liveBytes,68,4)
            [Buffer]::BlockCopy([BitConverter]::GetBytes([uint64](Get-SceneWord)),0,$liveBytes,72,8)
            # Publish the casque controls before the fresh confirmation token.
            $hpWord = if ($headphoneModel.SelectedIndex -eq 1) {[int](1 -bor ([int]$correctionAmount.Value -shl 8))} else {0}
            $write.SetValue('HeadphoneCorrectionV1',$hpWord,[Microsoft.Win32.RegistryValueKind]::DWord)
            $write.SetValue('DirectionalRoomV1',[int]$directionalChoice.SelectedIndex,[Microsoft.Win32.RegistryValueKind]::DWord)
            $script:pendingCorrectionText = if ($processing.SelectedIndex -eq 1 -or $hpWord -eq 0 -or $correctionAmount.Value -eq 0) {
                if ($script:uiEnglish) {'Confirmed: correction bypassed.'} else {'Confirmé : correction inactive.'}
            } else {
                if ($script:uiEnglish) {"Confirmed: correction $($correctionAmount.Value)%."} else {"Confirmé : correction $($correctionAmount.Value) %."}
            }
            $script:pendingRoomText = if ($processing.SelectedIndex -eq 1 -or $roomBox.SelectedIndex -eq 0) {
                if ($script:uiEnglish) {'Confirmed: room bypassed.'} else {'Confirmé : pièce inactive.'}
            } elseif ($directionalChoice.SelectedIndex -in @(1,2) -and $spatial.Value -eq 0) {
                if ($script:uiEnglish) {'Confirmed: directional reflection inactive at 0% spatial strength.'} else {'Confirmé : directionnel inactif à 0 % de spatialisation.'}
            } else {
                if ($script:uiEnglish) {"Confirmed: $($roomBox.SelectedItem) / $($directionalChoice.SelectedItem)."} else {"Confirmé : $($roomBox.SelectedItem) / $($directionalChoice.SelectedItem)."}
            }
            $write.SetValue('LiveDspSettings',$liveBytes,[Microsoft.Win32.RegistryValueKind]::Binary)
            $script:current = $slider.Value
            $script:currentDirect = $processing.SelectedIndex
            $script:currentBands = $bandValues
            $script:dspStatus = (T 'DSP : publié, confirmation indisponible.')
            $correctionNotice.Text = $script:dspStatus
            $roomNotice.Text = $script:dspStatus
            if ($ackAvailable) {
                $script:dspStatus = (T 'DSP : publié, en attente d''un flux traité.')
                $correctionNotice.Text = $script:dspStatus
                $roomNotice.Text = $script:dspStatus
                $script:dspDeadline = [datetime]::UtcNow.AddSeconds(10)
                $ackTimer.Start()
            }
            $write.SetValue('MakeupGainDb',[int]$slider.Value,[Microsoft.Win32.RegistryValueKind]::DWord)
            $write.SetValue('DirectStereo',[int]$processing.SelectedIndex,[Microsoft.Win32.RegistryValueKind]::DWord)
            $bytes = [byte[]]::new(40)
            [Buffer]::BlockCopy($bandValues,0,$bytes,0,40)
            $write.SetValue('EqBands',$bytes,[Microsoft.Win32.RegistryValueKind]::Binary)
        } finally { $write.Dispose() }
    } catch {
        if ($script:dspStatus -eq (T 'DSP : publication en cours.')) {
            Close-DspAck
            $script:dspStatus = (T 'DSP : échec de publication : ') + $_.Exception.Message
            $correctionNotice.Text = $script:dspStatus
            $roomNotice.Text = $script:dspStatus
            return $false
        } else {
            $script:dspStatus += (T ' Sauvegarde legacy incomplète.')
        }
    }
    return $true
}
function Apply-HardwareLevels {
    $script:codecStatus = (T 'Codec : commande en cours.')
    Update-Notice
    try {
        $codec = [DgxCodecControl]::ApplyHeadphone($devices[0].InstanceId,$modeBox.SelectedIndex,$balance.Value)
        $script:currentMode = $modeBox.SelectedIndex
        $script:currentBalance = $balance.Value
        $script:codecStatus = if ($script:uiEnglish) { 'DAC commanded/read back: L {0:0.0} dB / R {1:0.0} dB (voltage unmeasured)' -f (-0.5*$codec[0]),(-0.5*$codec[1]) } else { 'DAC commandé/relu : G {0:0.0} dB / D {1:0.0} dB (tension non mesurée)' -f (-0.5*$codec[0]),(-0.5*$codec[1]) }
        try {
            $write = $root.CreateSubKey($keyName)
            try {
                $write.SetValue('HeadphoneMode',[int]$currentMode,[Microsoft.Win32.RegistryValueKind]::DWord)
                $write.SetValue('DacBalanceCode',[int]$currentBalance,[Microsoft.Win32.RegistryValueKind]::DWord)
            } finally { $write.Dispose() }
        } catch { $script:codecStatus += (T ' Sauvegarde incomplète.') }
    } catch { $script:codecStatus = (T 'Codec : non confirmé : ') + $_.Exception.Message }
}
$apply.Add_Click({
    if ((Publish-DgxDsp) -eq 'invalid') { return }
    Apply-HardwareLevels
    # Capture failures cannot roll back the already confirmed headphone DAC.
    try {
        [DgxCodecControl]::ApplyMicGain($devices[0].InstanceId,$mic.Value)
        $script:currentMic = $mic.Value
        $write = $root.CreateSubKey($keyName)
        try { $write.SetValue('MicGainCode',[int]$currentMic,[Microsoft.Win32.RegistryValueKind]::DWord) }
        finally { $write.Dispose() }
    } catch { $script:codecStatus += ' / Mic PGA: ' + $_.Exception.Message }
    try {
        $requestedSource = $micSource.SelectedIndex
        $actualSource = [DgxCodecControl]::ReadMicSource($devices[0].InstanceId)
        if ($actualSource -ne $requestedSource) {
            [DgxCodecControl]::SelectMicSource($devices[0].InstanceId,$requestedSource)
        }
        $script:currentMicSource = $requestedSource
        $write = $root.CreateSubKey($keyName)
        try { $write.SetValue('MicSource',[int]$currentMicSource,[Microsoft.Win32.RegistryValueKind]::DWord) }
        finally { $write.Dispose() }
        $micResult.Text = (T 'Entrée micro confirmée : ') + $micSource.SelectedItem
    } catch { $micResult.Text = (T 'Entrée micro non confirmée. Fermez les applications de capture et réessayez : ') + $_.Exception.Message }
    try {
        $route = $hpOutput.SelectedIndex
        if ($route -ne $currentHeadphoneOutput) {
            [DgxCodecControl]::SelectHeadphoneOutput($devices[0].InstanceId,$route)
            $script:currentHeadphoneOutput = $route
            $write=$root.CreateSubKey($keyName)
            try { $write.SetValue('HeadphoneOutput',[int]$route,[Microsoft.Win32.RegistryValueKind]::DWord) }
            finally { $write.Dispose() }
            $script:codecStatus += (T ' Sortie casque demandée : redémarrer Windows à volume faible.')
        }
    } catch { $script:codecStatus += (T ' Sortie casque non confirmée : ') + $_.Exception.Message }
    Update-Notice
})

$script:meterSession = $null
$script:meterChild = $null
$meterTimer = New-Object Windows.Forms.Timer
$meterTimer.Interval = 100
$script:meterStatus = ''
function Start-Meters {
    try {
        $script:meterSession = New-Object DgxMeterSession
        $key = $root.CreateSubKey($keyName)
        try { $key.SetValue('MeterToken',$script:meterSession.Token,[Microsoft.Win32.RegistryValueKind]::Binary) }
        finally { $key.Dispose() }
    } catch {
        if ($null -ne $script:meterSession) { $script:meterSession.Dispose(); $script:meterSession = $null }
        $script:meterStatus = (T 'Télémétrie APO indisponible : ') + $_.Exception.Message
        Write-Warning $script:meterStatus
    }
    try {
        $exe = Verified-Diagnostic
        $script:meterChild = New-Object DgxChild($exe,"--meters $PID")
    } catch { Write-Warning ((T 'Mesure Windows indisponible : ') + $_.Exception.Message) }
    $meterTimer.Start()
}
function Stop-Meters {
    $meterTimer.Stop()
    if ($null -ne $script:meterChild) { $script:meterChild.Dispose(); $script:meterChild = $null }
    if ($null -ne $script:meterSession) {
        try {
            $key = $root.OpenSubKey($keyName,$true)
            if ($null -ne $key) {
                try {
                    $token = $key.GetValue('MeterToken',$null)
                    if ($token -is [byte[]] -and [Convert]::ToBase64String($token) -eq [Convert]::ToBase64String($script:meterSession.Token)) { $key.DeleteValue('MeterToken',$false) }
                } finally { $key.Dispose() }
            }
        } catch { Write-Warning $_.Exception.Message }
        $script:meterSession.Dispose(); $script:meterSession = $null
    }
}
$meterTimer.Add_Tick({
    $data = $null
    $capture = -1.0; $render = -1.0
    try {
        if ($null -ne $script:meterSession) { $data = $script:meterSession.ReadAndReset() }
        if ($null -ne $script:meterChild -and -not $script:meterChild.Done) {
            $line = $script:meterChild.Last
            if ($line -match '^METER (-?[0-9.]+) (-?[0-9.]+)$') {
                $render = [double]::Parse($Matches[1],[Globalization.CultureInfo]::InvariantCulture)
                $capture = [double]::Parse($Matches[2],[Globalization.CultureInfo]::InvariantCulture)
            }
        }
        if ($null -ne $data -and $data.Length -eq 25 -and $data[19] -gt 0) {
            $script:timingMax = [Math]::Max($script:timingMax,$data[19])
            $script:timingRatio = [Math]::Max($script:timingRatio,$data[20])
            $script:timingOver = $script:timingOver -or ($data[21] -ne 0)
            $script:timingError = $script:timingError -or ($data[22] -ne 0)
            $timingLabel.Text = ((T 'APO : maximum {0} µs ; {1:0.0} % de la durée du bloc.') -f $script:timingMax,($script:timingRatio/10)) + [Environment]::NewLine + ((T 'Dépassement observé : {0} ; erreur DSP : {1}.') -f $(if ($script:timingOver) {(T 'oui')} else {(T 'non')}),$(if ($script:timingError) {(T 'oui')} else {(T 'non')}))
        }
        $outputMeter.UpdateLevels($data,$capture,$render)
        $micMeter.UpdateLevels($data,$capture,$render)
        $sceneMeter.UpdateLevels($data,$capture,$render)
    } catch { Write-Warning ((T 'Mesures : ') + $_.Exception.Message) }
    if ($null -ne $script:micChild) {
        $text = $script:micChild.Result
        if ($text) { $micResult.Text = $text.Replace('MIC_REPLAY',(T 'Réécoute en cours...')) }
        if ($script:micChild.Done) {
            $script:micChild.Finish()
            $text = $script:micChild.Result
            if ($text) { $micResult.Text = $text.Replace('MIC_REPLAY',(T 'Réécoute terminée.')) }
            $code = $script:micChild.ExitCode
            if ($code -eq 4) { $micResult.Text = (T 'Signal absent ou très faible : ') + $text }
            elseif ($code -ne 0) { $micResult.Text = (T 'Test non concluant (') + $code + ') : ' + $text }
            elseif (-not $text) { $micResult.Text = (T 'Test terminé.') }
            Stop-Mic
        }
    }
})
$pages['Écoute'].Visible = $true
$buttons['Écoute'].BackColor = $accent
$buttons['Écoute'].ForeColor = $bg
try {
    try {
        $actual = [DgxCodecControl]::Read($devices[0].InstanceId)
        $script:codecStatus = ((T 'Codec actuel : DAC A/B {0:X2}/{1:X2}, PGA A/B {2:X2}/{3:X2}.') -f $actual[0],$actual[1],$actual[2],$actual[3])
    } catch { $script:codecStatus = (T 'Lecture codec indisponible : ') + $_.Exception.Message }
    Update-Notice
    Start-Meters
    [void]$form.ShowDialog()
}
finally { Stop-Mic; Stop-Meters; $meterTimer.Dispose(); Close-DspAck; $ackTimer.Dispose(); $form.Dispose(); $root.Dispose() }
