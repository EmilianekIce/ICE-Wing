# P.14.0 krok 3: podsumowanie spisu kart do automatyzacji.
# Uruchamiac z korzenia repo: python -I tools/automation/summary.py
# Czyta docs/automation/*.csv i odswieza sekcje "Podsumowanie" w docs/automation/README.md (miedzy znacznikami).
import csv, os, re, collections, io

D = os.path.join('docs', 'automation')
FILES = ['pilots-a', 'pilots-b', 'upgrades-a', 'upgrades-b', 'other']
BEGIN = '<!-- PODSUMOWANIE:BEGIN -->'
END = '<!-- PODSUMOWANIE:END -->'

# Synonimy nazw NEW (klucz: nazwa po zamianie '::' na '.', male litery) -> nazwa wspolna.
SYN = {
    'condcount': 'Cond.NumCmp', 'cond.cmp': 'Cond.NumCmp', 'cond.numcmp': 'Cond.NumCmp',
    'shipname': 'Cond.ShipName', 'cond.shiptype': 'Cond.ShipName', 'cond.hascard': 'Cond.ShipName',
    'cond.shiptype/name': 'Cond.ShipName',
    'cond.evaction': 'Cond.EvAction', 'evactioncolor': 'Cond.EvAction', 'cond.actioncolor': 'Cond.EvAction',
    'cond.attack.arc': 'Cond.AttackArc', 'arcsel.attackarc': 'Cond.AttackArc', 'cond.attackarc': 'Cond.AttackArc',
    'lockedby': 'Cond.LockOn', 'cond.haslockon': 'Cond.LockOn', 'lockon': 'Cond.LockOn', 'cond.lockon': 'Cond.LockOn',
    'cond.lockedby': 'Cond.LockOn',
    'revealedmaneuver': 'Cond.RevealedManeuver', 'cond.revealedmaneuver': 'Cond.RevealedManeuver',
    'hook.redwhilestressed': 'Hook.RedManeuverWhileStressed',
    'hook.ignoreattackrequirement': 'Hook.IgnoreAttackReq',
    'passive.aura': 'Passive.Aura',
    'timed.valuenum': 'Timed.ValueNum', 'timednum': 'Timed.ValueNum',
    'step.dicereroll.face': 'DiceReroll.Face', 'dicereroll.face': 'DiceReroll.Face',
    'dicereroll.faces': 'DiceReroll.Face', 'rerollface': 'DiceReroll.Face',
    'attackflag.notokenspend': 'AttackFlag.NoTokenSpend', 'attackflag.nospendtokens': 'AttackFlag.NoTokenSpend',
    'cond.limited': 'Cond.Limited', 'window.afterneutralize': 'Window.AfterNeutralize',
    'cond.hasupgrade': 'Cond.HasUpgrade', 'cond.hascondition': 'Cond.HasCondition',
    'cond.attackhistory': 'Cond.AttackHistory', 'attackhistory': 'Cond.AttackHistory',

    'bonusattack.arc': 'BonusAttack.Arc',
    'cond.movedthrough': 'Cond.MovedThrough', 'cond.obstacleinrange': 'Cond.ObstacleInRange',
    'cond.obstructedby': 'Cond.ObstructedBy', 'cond.deviceinrange': 'Cond.DeviceInRange',

    'step.setdial': 'Step.SetDial', 'setdial': 'Step.SetDial',
    'step.setmaneuver': 'Step.SetManeuver',

    'step.destroyself': 'Step.Destroy', 'step.destroy': 'Step.Destroy',
    'num.damagecards': 'Num.DamageCards', 'cond.hasshipability': 'Cond.HasShipAbility',
    'ev.shieldlost': 'Ev.ShieldLost', 'ev.maneuverskipped': 'Ev.ManeuverSkipped',
}
NAME_RE = re.compile(r'NEW:([^;,\s(){}|=!<>]+)')
ENGINE_ORDER = ['P.13.1', 'P.13.2', 'P.13.3', 'P.13.4', 'P.13.5', '13', '14', '15']
WAVES = ['W%d' % i for i in range(10)]


def canon(n):
    n = n.replace('::', '.').rstrip('.')
    return SYN.get(n.lower(), n)


rows = []
for f in FILES:
    with open(os.path.join(D, f + '.csv'), encoding='utf-8', newline='') as fh:
        for r in csv.DictReader(fh):
            r['_file'] = f
            rows.append(r)
by = collections.defaultdict(list)
for r in rows:
    by[r['xws']].append(r)


def resolve(r):
    k = r['same_as']
    if not k:
        return r
    seen = 0
    while k and seen < 10:
        seen += 1
        if ':' in k:
            t, x = k.split(':', 1)
            c = [q for q in by.get(x, []) if q['typ'] == t]
        else:
            c = by.get(k, [])
            c = [q for q in c if q['typ'] == r['typ']] or c
        if not c:
            return None
        t = c[0]
        if not t['same_as']:
            return t
        k = t['same_as']
    return None


unresolved = 0
for r in rows:
    t = resolve(r)
    if t is None:
        unresolved += 1
        t = r
    r['_k'] = t['klasa']
    r['_w'] = t['fala']
    r['_e'] = t['etap_silnika']
    r['_p'] = t['potrzeby']
    r['_u'] = t['uwaga']
    r['_inh'] = bool(r['same_as'])
    r['_dmg'] = r['typ'] == 'damage'
    r['_grp'] = 'dmg' if r['_dmg'] else ('xwa' if r['xwa'] == 'tak' else 'pusty')

out = io.StringIO()


def P(s=''):
    out.write(s + '\n')


P('## Podsumowanie')
P()
P('Wygenerowane przez `python -I tools\\automation\\summary.py` (nie edytować ręcznie). Wiersze z `same_as` dziedziczą klasę, falę, etap, '
  'potrzeby i powód po kluczu pierwszej karty o tym samym tekście; liczby to **karty** (z dziedziczącymi). '
  'Nierozwiązane `same_as`: %d.' % unresolved)
P()
P('### Karty na klasę')
P()
P('| Grupa | D | S | N | Razem |')
P('|---|---|---|---|---|')
groups = [('XWA (bez uszkodzeń)', 'xwa'), ('pusty `rulesets` (poza XWA)', 'pusty'), ('karty uszkodzeń', 'dmg')]
for name, g in groups:
    sel = [r for r in rows if r['_grp'] == g]
    c = collections.Counter(r['_k'] or '?' for r in sel)
    P('| %s | %d | %d | %d | %d |' % (name, c['D'], c['S'], c['N'], len(sel)))
P('| **Razem** | %d | %d | %d | %d |' % tuple([sum(1 for r in rows if r['_k'] == k) for k in 'DSN'] + [len(rows)]))
P()
dm = [r for r in rows if r['_dmg']]
core = [r for r in dm if r['_e'] == '-']
P('Karty uszkodzeń: %d, z tego %d już w rdzeniu (`etap_silnika` = `-`), %d do zrobienia (etapy: %s).' % (
    len(dm), len(core), len(dm) - len(core),
    ', '.join('%s: %d' % kv for kv in sorted(collections.Counter(r['_e'] for r in dm if r['_e'] != '-').items()))))
P()
P('### Udział S wśród zdolności XWA')
P()
xwa = [r for r in rows if r['_grp'] == 'xwa']
dsx = [r for r in xwa if r['_k'] in ('D', 'S')]
sx = [r for r in dsx if r['_k'] == 'S']
dsd = dsx + [r for r in dm if r['_k'] in ('D', 'S')]
sd = [r for r in dsd if r['_k'] == 'S']
pct1 = 100.0 * len(sx) / max(1, len(dsx))
pct2 = 100.0 * len(sd) / max(1, len(dsd))
P('- Zdolności = D + S (bez N). Bez kart uszkodzeń: S = %d z %d = **%.1f%%**.' % (len(sx), len(dsx), pct1))
P('- Z kartami uszkodzeń: S = %d z %d = **%.1f%%**.' % (len(sd), len(dsd), pct2))
P('- Dla porównania, z N w mianowniku (bez uszkodzeń): %d z %d = %.1f%%.' % (len(sx), len(xwa), 100.0 * len(sx) / max(1, len(xwa))))
P()

P('### Fale i etapy silnika')
P()
P('Karty D+S (z dziedziczącymi, razem z kartami uszkodzeń i pustym `rulesets`), bez N.')
P()
act = [r for r in rows if r['_k'] in ('D', 'S')]
cw = collections.Counter(r['_w'] for r in act)
P('| Fala | ' + ' | '.join(WAVES) + ' | inne |')
P('|---|' + '---|' * (len(WAVES) + 1))
P('| Karty | ' + ' | '.join(str(cw[w]) for w in WAVES) + ' | %d |' % sum(v for k, v in cw.items() if k not in WAVES))
P()
ce = collections.Counter(r['_e'] for r in act)
P('| Etap | ' + ' | '.join(ENGINE_ORDER) + ' | `-` (w rdzeniu) | inne |')
P('|---|' + '---|' * (len(ENGINE_ORDER) + 2))
P('| Karty | ' + ' | '.join(str(ce[e]) for e in ENGINE_ORDER) + ' | %d | %d |' % (
    ce['-'], sum(v for k, v in ce.items() if k not in ENGINE_ORDER and k != '-')))
P()

newcards = collections.defaultdict(list)
for r in rows:
    if r['_k'] not in ('D', 'S'):
        continue
    for n in set(canon(n) for n in NAME_RE.findall(r['_p'])):
        newcards[n].append(r)
cnt = {n: len(v) for n, v in newcards.items()}
order = sorted(cnt, key=lambda n: (-cnt[n], n))
P('### Tabela synonimów NEW')
P()
P('Nazwy `NEW:` z plików ujednolicone przed liczeniem (`::` czytane jak `.`, wielkość liter pomijana, argumenty w nawiasie odcięte).')
P()
inv = collections.defaultdict(list)
for k, v in SYN.items():
    inv[v].append(k)
P('| Nazwa wspólna | Warianty |')
P('|---|---|')
for v in sorted(inv):
    P('| `%s` | %s |' % (v, ', '.join('`%s`' % x for x in sorted(inv[v]))))
P()
P('### Globalna lista `NEW:*` (liczba kart D+S, malejąco; od 3 kart)')
P()
P('Różnych nazw: %d; kart z co najmniej jednym NEW: %d.' % (len(order), len(set(id(r) for v in newcards.values() for r in v))))
P()
P('| NEW | Kart | w tym S |')
P('|---|---|---|')
for n in order:
    if cnt[n] >= 3:
        P('| `%s` | %d | %d |' % (n, cnt[n], sum(1 for r in newcards[n] if r['_k'] == 'S')))
P()
low = [n for n in order if cnt[n] < 3]
P('### NEW z globalnie mniej niż 3 kartami (kandydaci na S)')
P()
P('%d nazw. "Karty D" = karty klasy D, które od nich zależą.' % len(low))
P()
P('| NEW | Kart | w tym D |')
P('|---|---|---|')
for n in low:
    P('| `%s` | %d | %d |' % (n, cnt[n], sum(1 for r in newcards[n] if r['_k'] == 'D')))
P()
dlow = set(id(r) for n in low for r in newcards[n] if r['_k'] == 'D')
P('Razem kart D zależnych od NEW z listy < 3 kart: %d.' % len(dlow))
P()

P('### Lista S z powodami')
P()
sl = [r for r in rows if r['_k'] == 'S' and not r['_inh']]
P('%d kart S (+%d dziedziczących). Powód = fragment `uwaga` po `klasyfikacja: S:`.' % (
    len(sl), sum(1 for r in rows if r['_k'] == 'S' and r['_inh'])))
P()
P('| Klucz | Typ | Etap | Powód |')
P('|---|---|---|---|')
for r in sl:
    m = re.search(r'klasyfikacja:\s*S:\s*(.*)$', r['_u'])
    why = (m.group(1) if m else r['_u']).replace('|', '/').replace('\n', ' ')
    P('| `%s` | %s | %s | %s |' % (r['xws'], r['typ'], r['_e'], why))
P()


# --- Kontrola P-D14 pkt 13: rodzina NEW (plaski / strukturalny) i S po przeklasyfikowaniu ---
# Regula wg nazwy elementu (jawnie):
#  1. Nazwa z >=3 segmentami albo z segmentem zaczynajacym sie od malej litery (pole istniejacego elementu,
#     np. Step.BonusAttack.exclude, Step.Lock.TransferHolder, DiceChange.fromAny) = PLASKI (parametr).
#  2. Glowa nazwy w STRUCT_HEADS (Step, Ev, Window, Cost, ChooseBy, Target, ObjectTarget, ManeuverOption) = STRUKTURALNY.
#  3. Nazwy bez kropki: STRUCT_BARE (reczna lista) = STRUKTURALNY.
#  4. Cala reszta (Cond, Num, Hook, AttackFlag, Passive, ShipRef, CardSel, ActionKind, Side, Token, parametry
#     i nazwy bez kropki spoza STRUCT_BARE) = PLASKI.
STRUCT_HEADS = {'Step', 'Ev', 'Window', 'Cost', 'ChooseBy', 'Target', 'ObjectTarget', 'ManeuverOption'}
STRUCT_BARE = {'WindowOther', 'GrantEvAction', 'DealCard', 'KeepTokenEndPhase', 'CostNum', 'Res.MissionPoint'}


def family(n):
    if n in STRUCT_BARE:
        return 'strukturalny'
    seg = n.split('.')
    if len(seg) >= 3 or any(s[:1].islower() for s in seg[1:]):
        return 'plaski'
    if seg[0] in STRUCT_HEADS:
        return 'strukturalny'
    return 'plaski'


fam = {n: family(n) for n in order}
lowstruct = set(n for n in low if fam[n] == 'strukturalny')
lowflat = [n for n in low if fam[n] == 'plaski']
moved = []
for r in rows:
    if r['_k'] != 'D':
        continue
    if any(canon(n) in lowstruct for n in NAME_RE.findall(r['_p'])):
        moved.append(r)
mid_ = set(id(r) for r in moved)


def newk(r):
    return 'S' if id(r) in mid_ else r['_k']


sx2 = [r for r in dsx if newk(r) == 'S']
sd2 = [r for r in dsd if newk(r) == 'S']
pct1b = 100.0 * len(sx2) / max(1, len(dsx))
pct2b = 100.0 * len(sd2) / max(1, len(dsd))
P('### Kontrola P-D14 pkt 13: rodzina NEW z 1-2 kartami')
P()
P('Reguła klasyfikacji (w `tools\\automation\\summary.py`, `family`): nazwa z co najmniej 3 segmentami albo z polem pisanym małą literą '
  '(`Step.BonusAttack.exclude`, `DiceChange.fromAny`) = **płaski** (parametr); głowa `Step`/`Ev`/`Window`/`Cost`/`ChooseBy`/`Target`/'
  '`ObjectTarget`/`ManeuverOption` = **strukturalny**; nazwy bez kropki: strukturalne tylko z ręcznej listy (%s); reszta (`Cond`, `Num`, `Hook`, '
  '`AttackFlag`, `Passive`, `ShipRef`, `CardSel`, ...) = **płaski**. Karta D zależna od choć jednego strukturalnego `NEW` z mniej niż 3 kartami '
  'przechodzi do S (S zostaje S).' % ', '.join('`%s`' % x for x in sorted(STRUCT_BARE)))
P()
P('- Nazw `NEW` z 1-2 kartami: %d, w tym płaskich %d (zostają w słowniku, karty D), strukturalnych %d (kod per karta).' % (
    len(low), len(lowflat), len(lowstruct)))
P('- Kart przeniesionych D -> S: **%d** (z dziedziczącymi; w tym kart uszkodzeń: %d).' % (len(moved), sum(1 for r in moved if r['_dmg'])))
P('- Udział S przed: %.1f%% (XWA bez uszkodzeń), %.1f%% (z uszkodzeniami); po: S = %d z %d = **%.1f%%**, z uszkodzeniami S = %d z %d = **%.1f%%**.' % (
    pct1, pct2, len(sx2), len(dsx), pct1b, len(sd2), len(dsd), pct2b))
P('- Próg 15%%: %s.' % ('PRZEKROCZONY (-> architekt)' if max(pct1b, pct2b) > 15 else 'nie przekroczony'))
P()
P('| Strukturalny NEW (1-2 karty) | Kart | w tym D (-> S) |')
P('|---|---|---|')
for n in sorted(lowstruct, key=lambda n: (-cnt[n], n)):
    P('| `%s` | %d | %d |' % (n, cnt[n], sum(1 for r in newcards[n] if r['_k'] == 'D')))
P()

P('### Bramka P.14.0')
P()
P('- Próg S: 15%% zdolności XWA. Wynik: **%.1f%%** (bez uszkodzeń), %.1f%% (z uszkodzeniami) -> %s.' % (
    pct1, pct2, 'PRZEKROCZONY' if max(pct1, pct2) > 15 else 'nie przekroczony'))


def exempt(n, rs):
    # zdarzenie/hak etapow 13-14: nazwa Ev/Window/Hook i wszystkie karty z etapem 13 lub 14
    return n.split('.')[0] in ('Ev', 'Window', 'Hook') and all(r['_e'] in ('13', '14') for r in rs)


big = [n for n in order if cnt[n] >= 10]
P('- NEW dotyczące co najmniej 10 kart: %d; poza wyjątkiem (zdarzenie/hak etapów 13-14): **%d**.' % (
    len(big), sum(1 for n in big if not exempt(n, newcards[n]))))
P()
P('| NEW | Kart | Wyjątek (Ev/Window/Hook, etapy 13-14) |')
P('|---|---|---|')
for n in big:
    P('| `%s` | %d | %s |' % (n, cnt[n], 'tak' if exempt(n, newcards[n]) else 'nie'))
P()
mid = [n for n in order if 3 <= cnt[n] <= 9]
P('NEW z 3-9 kartami (do zakresu najbliższego kroku P.13.x): %d nazw.' % len(mid))

block = BEGIN + '\n' + out.getvalue().rstrip('\n') + '\n' + END + '\n'
rp = os.path.join(D, 'README.md')
with open(rp, encoding='utf-8', newline='') as f:
    txt = f.read().replace('\r\n', '\n')
if BEGIN in txt and END in txt:
    a = txt.index(BEGIN)
    b = txt.index(END) + len(END) + 1
    txt = txt[:a] + block + txt[b:]
else:
    txt = txt.rstrip('\n') + '\n\n' + block
with open(rp, 'w', encoding='utf-8', newline='') as f:
    f.write(txt)
print('ok', len(rows), 'wierszy; S %.1f%% / %.1f%%; po pkt 13: %.1f%% / %.1f%%, przeniesionych %d' % (
    pct1, pct2, pct1b, pct2b, len(moved)))
