"""临时：量 Windows PowerShell 5.1 冷启动时间花在哪。每个 variant 在一台新机器上跑。"""
import os, re, subprocess, sys, threading, time
variant = sys.argv[1]
src = open("rust/crates/ip-tools/src/powershell.rs", encoding="utf-8").read()
names = re.findall(r'"([^"]+)",', src.split("const ENV")[1].split("];")[0])
env = dict(os.environ) if variant == "inherit" else {k: os.environ[k] for k in names if k in os.environ}
if variant == "modpath":
    env["PSModulePath"] = r"C:\Windows\System32\WindowsPowerShell\v1.0\Modules"
IMPORT = "Import-Module Microsoft.PowerShell.Management, Microsoft.PowerShell.Utility; " if variant == "import" else ""
EXE = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe"
CACHE = os.path.join(os.environ["LOCALAPPDATA"], r"Microsoft\Windows\PowerShell\ModuleAnalysisCache")
T0 = time.time()
# 第一句就记下进程起来多久，命令前后再记一次，分开“启动”和“找命令”。
WRAP = ("$p=[Diagnostics.Process]::GetCurrentProcess().StartTime; "
        "$a=([DateTime]::Now-$p).TotalSeconds; %s%s; $b=([DateTime]::Now-$p).TotalSeconds; "
        "[Console]::WriteLine('startup={0:n1} after={1:n1}' -f $a,$b)")
def run(label, command):
    t = time.time()
    try:
        r = subprocess.run([EXE, "-NoLogo", "-NoProfile", "-NonInteractive", "-OutputFormat", "Text", "-Command",
                            WRAP % (IMPORT, command)], env=env, capture_output=True, timeout=150, stdin=subprocess.DEVNULL)
        out = (r.stdout + r.stderr).decode("utf-8", "replace").strip().replace("\r\n", " | ")[-600:]
    except subprocess.TimeoutExpired:
        out = "TIMEOUT"
    print(f"[{t-T0:6.1f}] {label:22} total={time.time()-t:6.1f}s cache={os.path.exists(CACHE)} {out}", flush=True)
print(variant, "machine PSModulePath seen by runner:", os.environ.get("PSModulePath"))
run("nothing", "$null=1")
for i in range(2):
    run(f"Test-Path {i}", "$null=Test-Path x")
ts = [threading.Thread(target=run, args=(f"parallel {i}", "$null=Test-Path x")) for i in range(5)]
[t.start() for t in ts]; [t.join() for t in ts]
run("echo > file", "echo hi > t.txt; $null=cat t.txt")
run("Start-Process", "Start-Process powershell.exe -WindowStyle Hidden -Wait -ArgumentList '-NoProfile','-Command','exit'")
run("PSModulePath", "[Console]::WriteLine($env:PSModulePath)")
run("defender", "$s=Get-MpComputerStatus; [Console]::WriteLine($s.RealTimeProtectionEnabled)")
