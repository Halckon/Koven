"""Differential checks for whole-name, non-cascading report rewrites."""
from pathlib import Path
import subprocess, sys, json, hashlib

ref=Path("upstream/bin/ledger").resolve()
candidate=Path(sys.argv[1]).resolve()
base="""2023/06/01 * (64) City Store
    Expenses:Supplies    $17.00
    Assets:Cash

2023/06/03 Coffee
    Expenses:Meals    $8.00
    Assets:Cash
"""
rules="""payee-rewrite ^city st.*  Stationery Store
payee-rewrite City Store  Other
payee-rewrite Stationery  Cascade
account-rewrite suPPlies$\tCosts:Office
account-rewrite Costs  Cascade
"""
cases=[]
for cmd in (["reg"],["reg","Supplies"],["reg","Supplies","--related"],["print"],["print","Supplies"],["bal"],["accounts","Supplies"],["payees","Supplies"],["reg","Costs"],["csv"]):
    cases.append((rules+base,cmd,0))
cases += [(base+rules,["reg"],0),
          (rules+base,["reg","--account-rewrite","plies=Other:Goods","--payee-rewrite","City=Shop"],0),
          (rules+"--account-rewrite Supplies=Goods\n--payee-rewrite Store=Shop\n"+base,["reg"],0),
          (rules+"--account-rewrite Supplies=Goods\n--payee-rewrite Store=Shop\n"+base,["reg","--payee-rewrite","Store=First"],0),
          (base,["reg","--payee-rewrite","^ci=ABC","--payee-rewrite","ABC=XYZ","--account-rewrite","Expenses:.*=Everything"],0),
          (base,["reg","--payee-rewrite","City=A=B"],0),
          ("payee-rewrite Coffee  Tea=Cocoa\n"+base,["reg"],0),
          ("payee-rewrite City Store\n"+base,["reg"],1),
          ("account-rewrite\n"+base,["reg"],1),
          (base,["reg","--account-rewrite","Nonsense"],1)]
accent="""2024/09/09 (ŠŽ) Crème Brûlée
    Dépenses:École    $11.00  ; Hôtel
    Actifs:Banque
"""
for term in ("Ecole","@creme","#SZ","=Hotel","Dèpènsès","^depenses:ecole$"):
    cases.append((accent,["reg","--ignore-diacritics",term],0))
cases.append((accent,["reg","--ignore-diacritics","--account-rewrite","Ecole=School","--payee-rewrite","Creme=Food"],0))
cases.append((accent,["reg","--ignore-diacritics","-l","payee =~ /creme/"],0))
cases.append((accent,["reg","--ignore-diacritics","--format","%(to_string(/ÆßøřÞĲŋ÷×É日/))\\n"],0))
cases.append((accent,["reg","--ignore-diacritics","--format","%(to_string(/"+"".join(chr(i) for i in range(192,384))+"/))\\n"],0))
cases.append((accent,["reg","@creme"],0))
cases.append(("account-rewrite Supplies  Broken::Child\n"+base,["bal"],1))
cases.append((rules+base,["bal","Meals","--account",'"Prefix::New"'],1))
pivot='2024/01/01 Top\n    ; Priority:: 4\n    Expenses:Tea    30 EUR\n    Income:Sale\n\n2024/01/02 Other\n    ; Priority:: 3\n    Expenses:Tea    30 EUR\n    Income:Sale\n'
cases.append((pivot,["reg","--group-by","payee","--payee-rewrite","Top=New"],0))
cases.append((pivot,["bal","--pivot","Priority"],0))
cases.append((pivot,["bal","--pivot","Priority","Priority:4"],0))
cases.append((pivot.replace(":: 4",":: [2026-04-05]").replace(":: 3",":: [2025-03-18]"),["bal","--pivot","Priority","--date-format","%Y-%m-%d"],0))
cases.append((base,["bal","--flat","--account",'"Unused:"'],0))
cases.append((base,["bal","--flat","--pivot","code"],0))
cases.append((base.replace("2023/06/03 Coffee","2023/06/03 Coffee\n    ; :payee:"),["bal","--flat","--pivot","payee"],0))
# One visible child still has a separate row under a posted parent.
# A prefix that was only an ancestor may collapse. Grouping and filtering
# must not forget the posting whose report name changed.
for orig in ("Expenses:Food", "Expenses:Kitchen", "Expenses:Food:Baked"):
    for rule in ("", "account-rewrite Phone  Expenses:Food:Fresh\n"):
        journal = rule + f"""account-rewrite Food  Expenses:Groceries

2024/01/01 Grocer
    {orig}    $10.00
    Assets:Cash

2024/01/02 Carrier
    Expenses:Phone    $30.00
    Assets:Cash
"""
        for cmd in ("bal", "bal --group-by payee", "bal --flat", "bal Phone", "bal --depth 2"):
            cases.append((journal, cmd.split(), 0))
rows=[]
for data,args,expected in cases:
    cmd=["--args-only","--columns=80","-f","-",*args]
    outputs=[]
    for program in (ref,candidate):
        p=subprocess.run([program,*cmd],input=data.encode(),capture_output=True,timeout=5)
        outputs.append([p.returncode,p.stdout.decode(),p.stderr.decode()])
    assert outputs[0][0]==expected and (expected or outputs[0][1] or "Costs" in args or args==["reg","@creme"]), (cmd,outputs)
    rows.append(dict(args=cmd,input=hashlib.sha256(data.encode()).hexdigest(),reference=outputs[0],candidate=outputs[1],match=outputs[0]==outputs[1]))
print('matches',sum(r['match'] for r in rows),'of',len(rows),'unmatched',[i for i,r in enumerate(rows) if not r['match']])
Path(sys.argv[2]).write_text(json.dumps(rows,indent=2))
sys.exit(int(not all(r['match'] for r in rows)))
