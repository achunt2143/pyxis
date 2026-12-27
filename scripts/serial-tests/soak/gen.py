import sys
n=int(sys.argv[1]); o=['. /usr/bin/soak.sh; stty cols 250; for i in $(seq 1 200); do [ -e /run/pyxis/revealed ] && break; sleep .2; done; sleep 20; echo "DESKTOP $(cat /run/pyxis/revealed)"',
 'sample boot; idle 20 boot; lat rest']
for i in range(1,n+1):
    o+=[f'echo "CYCLE {i}"; launchall', 'browse', f'sample open{i}', f'lat open{i}',
    '#!pointer drag 640 60 500 200','#!pointer drag 500 200 700 90',
    '#!key meta_l tab','sleep 2','#!key esc','#!key meta_l','sleep 1.5','#!key esc','#!key meta_l spc','#!type notes','sleep 1','#!key esc','#!key esc',
    '#!keydown alt','#!key tab','sleep .5','#!key tab','#!keyup alt','#!key meta_l d','sleep 1.5','#!key meta_l d','sleep 1',
    f'churn & lat churn{i}; wait', f'services & lat services{i}; wait']
    if i%3==0: o+=['lock']
    if i%6==1 or i==n: o+=[f'#!shot soak-{i}']
    o+=['closeall', f'sleep 12; sample closed{i}; idle 25 {i}', 'health']
o+=['ls /home/geckouser/soak*.txt | wc -l; ls -la /home/geckouser | head -20','ls -la /var/log | sort -k5 -n | tail -12; du -sm /var/lib/pyxis/* | sort -n | tail; grep -c DEBUG /var/log/echo.log /var/log/evo.log',
 'grep -hE "ERROR|panick" /var/log/echo.log /var/log/evo.log | sed -E "s/^[^ ]+ +//; s/[0-9]{2,}/N/g" | sort | uniq -c | sort -rn | head -40',
 'grep -hE "WARN" /var/log/echo.log /var/log/evo.log | sed -E "s/^[^ ]+ +//; s/[0-9]+/N/g" | sort | uniq -c | sort -rn | head -40',
 'grep -hiE "error|denied" /var/log/vela.log | sed -E "s/[0-9]+/N/g" | cut -c1-200 | sort | uniq -c | sort -rn | head -40',
 'journalctl -p err -b --no-pager | sed -E "s/[0-9]+/N/g" | cut -c1-200 | sort | uniq -c | sort -rn | head -20; dmesg | tail -15',
 'ps -eo pid,user,rss,etimes,time,args --sort=-rss | head -20 | cut -c1-180']
open(sys.argv[2],'w').write('\n'.join(o)+'\n')
