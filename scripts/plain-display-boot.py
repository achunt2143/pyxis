#!/usr/bin/env python3
"""Boot the install disc, as a USB stick, on a virtual PC with a plain display.

    scripts/plain-display-boot.py OUTDIR ISO [--down N] [--cmd C]... [--late S]

serial-test.py gives the guest a GL graphics card, which hid that Evo never
started without one: on the first laptop the splash stayed up for good. This is
the other machine: `-vga std`, no GL, no render node. OUTDIR gets screenshots
(t<seconds>.png, late.png) and serial.log. `--down 1` picks "basic graphics",
`--down 2` Recovery. `--rw` lets the guest write its logs to the disc file, so
give it a copy. `--iommu` adds what a real laptop has: an Intel IOMMU with
interrupt remapping.
"""
import argparse, json, os, re, socket, subprocess, sys, time, shutil
p=argparse.ArgumentParser(); p.add_argument('name'); p.add_argument('iso'); p.add_argument('--down',type=int,default=0)
p.add_argument('--vga',default='std'); p.add_argument('--cmd',action='append',default=[]); p.add_argument('--boot',type=int,default=30)
p.add_argument('--shots',default='12,25'); p.add_argument('--rw',action='store_true'); p.add_argument('--extra',default=''); p.add_argument('--late',type=int,default=0); p.add_argument('--iommu',action='store_true')
a=p.parse_args(); d=a.name; os.makedirs(d,exist_ok=True)
shutil.copy('/usr/share/OVMF/OVMF_VARS_4M.fd',d+'/vars.fd')
for s in ('q','s'):
    try: os.unlink(f'{d}/{s}.sock')
    except FileNotFoundError: pass
gfx={'std':['-vga','std'],'virtio':['-vga','none','-device','virtio-vga']}[a.vga]
q=subprocess.Popen(['qemu-system-x86_64','-enable-kvm','-cpu','host','-smp','4','-m','4096','-machine','q35'+(',kernel-irqchip=split' if a.iommu else ''),*(['-device','intel-iommu,intremap=on'] if a.iommu else []),*gfx,'-display','none',
 '-drive','if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd','-drive',f'if=pflash,format=raw,file={d}/vars.fd',
 '-device','qemu-xhci','-device','usb-kbd','-drive',f'if=none,id=u,format=raw,file={a.iso}'+('' if a.rw else ',readonly=on'),'-device','usb-storage,drive=u,bootindex=0',
 '-serial',f'unix:{d}/s.sock,server,nowait','-qmp',f'unix:{d}/q.sock,server,nowait',*a.extra.split()])
try:
    t0=time.time(); time.sleep(1)
    def con(n):
        for _ in range(100):   # QEMU makes its sockets when it is ready, not at once
            s=socket.socket(socket.AF_UNIX)
            try: s.connect(f'{d}/{n}.sock'); return s
            except OSError:
                if q.poll() is not None: sys.exit('QEMU did not start')
                time.sleep(.2)
        sys.exit('QEMU never answered')
    ser=con('s'); ser.setblocking(False); qs=con('q'); f=qs.makefile('rw'); f.readline(); buf=b''
    def qmp(c,**k):
        f.write(json.dumps({'execute':c,'arguments':k})+'\n'); f.flush()
        while True:
            r=json.loads(f.readline())
            if 'event' not in r: return r
    def pump(sec):
        global buf
        e=time.time()+sec
        while time.time()<e:
            try: buf+=ser.recv(65536)
            except BlockingIOError: time.sleep(.05)
    def shot(n): print('shot',n,qmp('screendump',filename=f'{d}/{n}.png',format='png').get('error','ok'))
    qmp('qmp_capabilities')
    if a.down:
        while b'Boot in' not in buf and time.time()-t0<20: pump(.2)
        for _ in range(a.down): qmp('send-key',keys=[{'type':'qcode','data':'down'}]); pump(.3)
        qmp('send-key',keys=[{'type':'qcode','data':'ret'}])
    for t in [int(x) for x in a.shots.split(',')]:
        pump(max(0,t0+t-time.time())); shot(f't{t}')
    pump(max(0,t0+a.boot-time.time()))
    for i,c in enumerate(a.cmd):
        m=len(buf); ser.sendall((c+f"; echo DONE''{i}\n").encode())
        e=time.time()+15
        while f'DONE{i}'.encode() not in buf[m:] and time.time()<e: pump(.2)
        print(f'$ {c}\n'+re.sub(r'\x1b\[[0-9;?]*[a-zA-Z]|\r','',buf[m:].decode(errors='replace'))[-6000:])
    if a.late: pump(a.late); shot('late')
    open(d+'/serial.log','wb').write(buf)
finally: q.terminate(); q.wait()
