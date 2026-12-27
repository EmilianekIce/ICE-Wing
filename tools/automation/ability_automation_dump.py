import csv,json,sys,os
eff=os.path.join(os.environ['APPDATA'],'ICE-Wing','data','versions','2227f8dd81f6f555bf95e4e7c368982604bfa425b9c89a968fa9f586b3f28b69','data')
P={p['xws']:p for p in json.load(open(eff+'/pilots.json',encoding='utf-8'))}
U={u['xws']:u for u in json.load(open(eff+'/upgrades.json',encoding='utf-8'))}
BP={p['xws']:p for p in json.load(open('pack/data/pilots.json',encoding='utf-8'))}
BU={u['xws']:u for u in json.load(open('pack/data/upgrades.json',encoding='utf-8'))}
r=[x for x in csv.DictReader(open('docs/flycasual-cards.csv',encoding='utf-8')) if x['ops_token'] and x['type'] in('pilot','upgrade')]
out=[]
for i,x in enumerate(r):
    FIX={58:'sharabey-rz1awing',138:'066',145:'r2a3-battleofyavin',211:'roilinganger-legendsandrelics',61:'garvendreis-battleofyavin',149:'r2d2-battleofyavin',150:'r2d2-republic',151:'r2d2-resistance',169:'c3po-republic',170:'c3po-crew',174:'chewbacca-battleofyavin',175:'chewbacca-crew'}
    k=FIX.get(i) or x['xws']; t=x['type']
    if t=='pilot':
        d=P.get(k); txt=(d or {}).get('ability') or (d or {}).get('text') or ''
        sa=((d or {}).get('ship_ability') or {})
        xwa='XWA' in (BP.get(k) or {}).get('rulesets',[])
        extra=f" ch={d.get('charges')} f={d.get('force')}" if d else ''
        ship=(d or {}).get('ship','')
    else:
        d=U.get(k); sides=(d or {}).get('sides',[])
        txt=' || '.join(f"[{s.get('title')}] {s.get('ability') or s.get('text') or ''}" + (f" ch={s.get('charges')}" if s.get('charges') else '') + (f" f={s.get('force')}" if s.get('force') else '') for s in sides)
        xwa='XWA' in (BU.get(k) or {}).get('rulesets',[])
        extra=''; ship=(d or {}).get('slot','')
    out.append(f"#{i} {k} {t} {ship} XWA={xwa}{extra}\n  T: {txt}\n  FC: ask={x['asks_player']} ev={x['events']} tok={x['ops_token']} ch={x['ops_charge']} f={x['ops_force']} dice={'Y' if x['ops_dice'] else ''} mv={x['ops_move']} tgt={x['ops_target']} oth={x['ops_other']} for={x['foreign_ops']}")
open(sys.argv[1],'w',encoding='utf-8').write('\n'.join(out))
print(len(out), sum('XWA=False' in o for o in out))
