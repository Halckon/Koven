"""Cross-check transaction-level basis, primary commodity and gain display."""
import sys,subprocess,json,hashlib
from pathlib import Path
from itertools import product
source="""P 2021/04/01 $ 0.75 EUR
P 2021/04/10 $ 0.65 EUR

2021/04/02 Merchant
    Asset:Shares    3 ABC @ $2{date}
    Asset:Cash

{end}
"""
def invoke(app,data,args):
    p=subprocess.run([app,'--args-only','--columns=80','-f','-',*args],input=data.encode(),capture_output=True,timeout=5)
    return [p.returncode,p.stdout.decode(),p.stderr.decode()]
rows=[]
for rule,date,end,cmd in product(('', 'account-rewrite Shares  Asset:Stock\n','payee-rewrite Merchant  Purchase\n'),('', '  ; [2021/04/15]'),('P 2021/04/20 ABC $4','P 2021/04/20 ABC $1',''),('bal -V','bal -V --unrealized','bal -X EUR --unrealized','bal -G -X EUR','bal -G -V')):
    data=rule+source.format(date=date,end=end)
    a,b=[invoke(exe,data,cmd.split()) for exe in ('upstream/bin/ledger',sys.argv[1])]
    assert a[0]==0 and not a[2] and (a[1] or ' -G' in cmd)
    rows.append(dict(rule=rule,date=date,end=end,cmd=cmd,match=a==b,input=hashlib.sha256(data.encode()).hexdigest(),reference=a,candidate=b))
Path(sys.argv[2]).write_text(json.dumps(rows,indent=2))
print('valuation',sum(r['match'] for r in rows),len(rows))
sys.exit(int(not all(r['match'] for r in rows)))
