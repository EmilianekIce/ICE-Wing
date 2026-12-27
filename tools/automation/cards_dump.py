# Zrzut wszystkich kart XWA do CSV (PLAN.md P.14.0, krok 1). Uruchamiac z korzenia repo:
#   python -I tools/automation/cards_dump.py
# Wejscie: dane efektywne z magazynu gracza (wersja 2227f8dd...), docs/ability-automation.csv (P.11).
# Wyjscie: docs/automation/{pilots-a,pilots-b,upgrades-a,upgrades-b,other}.csv + README.md (liczby).
import csv, json, os, re, sys
from collections import Counter, OrderedDict

VER_PREFIX = '2227f8dd'
base = os.path.join(os.environ['APPDATA'], 'ICE-Wing', 'data', 'versions')
ver = [d for d in sorted(os.listdir(base)) if d.startswith(VER_PREFIX)]
assert len(ver) == 1, ver
eff = os.path.join(base, ver[0], 'data')
OUT = os.path.join('docs', 'automation')
os.makedirs(OUT, exist_ok=True)

def load(n):
    with open(os.path.join(eff, n), encoding='utf-8') as f:
        return json.load(f)

PILOTS = load('pilots.json')
UPGR = load('upgrades.json')
CONDS = load('conditions.json')
DAMAGE = load('damage_deck.json')['cards']

COLS = ['xws', 'typ', 'nazwa', 'xwa', 'same_as', 'tekst', 'wstepne', 'klasa', 'potrzeby', 'zdarzenia',
        'etap_silnika', 'fala', 'plik_ron', 'uwaga', 'stan']

def norm(t):
    return re.sub(r'\s+', ' ', t or '').strip()

def slug(s):
    return re.sub(r'[^a-z0-9]+', '', s.lower())

# ---- znaczniki wstepne ----
MARKS = [
    ('kosci', r'\b(dice|die|roll|rolls|rolled|reroll|rerolls|result|results|\[hit\]|\[critical hit\]|\[focus\]|\[evade\])\b|\[hit\]|\[critical hit\]'),
    ('namierzenie', r'\block(s|ed)?\b|\blocking\b'),
    ('ruch', r'\b(maneuver|maneuvers|move|moves|moved|boost|barrel roll|decloak|reposition|relocate|rotate|slam|execute|executing|speed|bearing|overlap|overlaps)\b|\[boost\]|\[barrel roll\]|\[slam\]'),
    ('urzadzenie', r'\b(device|devices|bomb|bombs|mine|mines|remote|remotes|drop|launch|detonate|detonates)\b'),
    ('przeszkoda', r'\b(obstacle|obstacles|asteroid|asteroids|debris|cloud|clouds)\b'),
    ('setup', r'\bsetup\b|\bplace forces\b|\bplace (each|1 or more|1|up to)\b|\bplacing\b|\bplaced\b|\bplace\b'),
    ('stan', r'\bcondition\b|\bconditions\b'),
    ('atak_dodatkowy', r'\bbonus\b.{0,40}\battack\b|\bperform (a|an|1) (additional )?(bonus )?(primary |secondary )?attack\b|\bbonus attack\b|\bextra attack\b'),
    ('dokowanie', r'\bdock(s|ed|ing)?\b|\bdocking\b|\bcarrier\b'),
]
MARKS = [(n, re.compile(p, re.I)) for n, p in MARKS]

def wstepne(txt):
    return ';'.join(n for n, rx in MARKS if rx.search(txt or ''))

# ---- grupy plikow RON (P.13.0) ----
PILOT_FILE = {
    'rebelalliance': 'pilots-rebel', 'galacticempire': 'pilots-empire', 'scumandvillainy': 'pilots-scum',
    'resistance': 'pilots-resistance', 'firstorder': 'pilots-firstorder', 'galacticrepublic': 'pilots-republic',
    'separatistalliance': 'pilots-separatist',
}
SLOT_FILE = {}
for slots, f in [
    (['Talent', 'Force Power'], 'upgrades-talent-force'),
    (['Crew', 'Gunner', 'Team', 'Command'], 'upgrades-crew-gunner'),
    (['Astromech', 'Tactical Relay'], 'upgrades-astromech-relay'),
    (['Cannon', 'Missile', 'Torpedo', 'Turret'], 'upgrades-weapons'),
    (['Device'], 'upgrades-device'),
    (['Modification', 'Configuration', 'Title'], 'upgrades-mod-config-title'),
    (['Tech', 'Sensor', 'Illicit'], 'upgrades-tech-sensor-illicit'),
]:
    for s in slots:
        SLOT_FILE[s] = f

# podzial: piloci wg frakcji, ulepszenia wg slotu (bilans wierszy ~ polowa)
PILOT_A = {'rebelalliance', 'galacticempire', 'galacticrepublic'}
UPGR_A = {'Crew', 'Talent', 'Missile', 'Cannon', 'Torpedo', 'Turret', 'Illicit', 'Sensor', 'Team', 'Command'}

# ---- klasyfikacja P.11 -> uwaga ----
FIX = {58: 'sharabey-rz1awing', 138: '066', 145: 'r2a3-battleofyavin', 211: 'roilinganger-legendsandrelics',
       61: 'garvendreis-battleofyavin', 149: 'r2d2-battleofyavin', 150: 'r2d2-republic', 151: 'r2d2-resistance',
       169: 'c3po-republic', 170: 'c3po-crew', 174: 'chewbacca-battleofyavin', 175: 'chewbacca-crew'}
P11 = {}
with open(os.path.join('docs', 'ability-automation.csv'), encoding='utf-8', newline='') as f:
    for x in csv.DictReader(f):
        k = FIX.get(int(x['fc_idx'])) or x['xws']
        parts = ['P.11 fala=' + x['fala'] + '/' + x['fala_bazowa'], x['may_must']]
        if x['braki_twarde']: parts.append('braki_twarde=' + x['braki_twarde'])
        if x['braki_miekkie']: parts.append('braki_miekkie=' + x['braki_miekkie'])
        if x['elementy_v2']: parts.append('elementy_v2=' + x['elementy_v2'])
        if x['uwaga']: parts.append(x['uwaga'])
        P11[(x['typ'], k)] = ' ; '.join(p for p in parts if p)
used11 = set()

rows = []  # (plik, dict)

def row(plik, xws, typ, nazwa, xwa, tekst, plik_ron, uwaga_extra=''):
    r = OrderedDict((c, '') for c in COLS)
    r.update(xws=xws, typ=typ, nazwa=nazwa, xwa=xwa, tekst=tekst, wstepne=wstepne(tekst), plik_ron=plik_ron)
    u = []
    key = (typ, xws)
    if typ in ('pilot', 'upgrade') and key in P11:
        used11.add(key)
        u.append(P11[key])
    if uwaga_extra: u.append(uwaga_extra)
    r['uwaga'] = ' | '.join(u)
    rows.append((plik, r))

# piloci
for p in PILOTS:
    xwa = 'tak' if 'XWA' in p.get('rulesets', []) else ('nie_pusty_rulesets' if not p.get('rulesets') else 'nie')
    sa = p.get('ship_ability')
    ex = ('ship_ability: ' + sa['name']) if sa else ''
    if not (p.get('ability') or '').strip() and p.get('text'):
        ex = (ex + ' ; ' if ex else '') + 'bez zdolnosci (tylko tekst fabularny)'
    row('pilots-a' if p['faction'] in PILOT_A else 'pilots-b', p['xws'], 'pilot', p['name'], xwa,
        norm(p.get('ability')), PILOT_FILE[p['faction']], ex)

# ulepszenia: wiersz na strone
for u in UPGR:
    xwa = 'tak' if 'XWA' in u.get('rulesets', []) else ('nie_pusty_rulesets' if not u.get('rulesets') else 'nie')
    f = SLOT_FILE[u['slot']]
    for i, s in enumerate(u['sides']):
        key = u['xws'] if i == 0 else u['xws'] + '-sideb'
        t = norm(s.get('ability') or s.get('text'))
        ex = []
        if not t and s.get('ship_ability'):
            t = norm(s['ship_ability'].get('text')); ex.append('ship_ability: ' + s['ship_ability']['name'])
        elif s.get('ship_ability'):
            ex.append('ship_ability: ' + s['ship_ability']['name'])
        if s.get('device'):
            d = s['device']
            t = (t + ' ' if t else '') + '[Device ' + d.get('name', '') + ': ' + norm(d.get('effect')) + ']'
        if i == 0 and len(u['sides']) > 1: ex.append('dwustronna (strona A)')
        if i == 1: ex.append('strona B karty ' + u['xws'])
        ex.append('slot ' + u['slot'])
        if i == 0:
            pass
        row('upgrades-a' if u['slot'] in UPGR_A else 'upgrades-b', key, 'upgrade', s.get('title') or u['name'], xwa, t, f, ' ; '.join(ex))

# zdolnosci statkow: wiersz na rozne (nazwa, tekst)
sa_map = OrderedDict()
for p in PILOTS:
    s = p.get('ship_ability')
    if s:
        sa_map.setdefault((s['name'], norm(s['text'])), []).append(p['ship'])
used_keys = set()
for (name, text), ships in sa_map.items():
    k = slug(name)
    if k in used_keys: k = k + '-' + ships[0]
    used_keys.add(k)
    sh = sorted(set(ships))
    row('other', 'shipability-' + k, 'ship_ability', name, 'tak', text, 'ship-abilities',
        'statki: ' + ','.join(sh) + ' ; pilotow: ' + str(len(ships)))

# stany, urzadzenia, zdalne
for c in CONDS:
    t = c.get('ability') or ''
    m = re.search(r'Types?:\s*([^\n]+)', t)
    types = m.group(1).lower() if m else ''
    typ = 'remote' if 'remote' in types else ('device' if 'device' in types else 'condition')
    row('other', c['xws'], typ, c['name'], 'tak', norm(re.sub(r'\n', ' ', t)) if False else norm(t.replace('\n', ' // ')),
        'conditions' if typ == 'condition' else 'devices', 'limited=' + str(c['limited']) if c.get('limited') else '')

# karty uszkodzen
for d in DAMAGE:
    row('other', 'damage-' + slug(d['title']), 'damage', d['title'], 'tak', norm(d.get('text')), '',
        'talia: ' + d.get('type', '') + ' x' + str(d.get('amount', 1)))

# ---- same_as (wspolna kolejnosc plikow) ----
ORDER = ['pilots-a', 'pilots-b', 'upgrades-a', 'upgrades-b', 'other']
rows.sort(key=lambda pr: ORDER.index(pr[0]))  # sort stabilny: kolejnosc danych zachowana
keycount = Counter(r['xws'] for _, r in rows)
first = {}
for plik, r in rows:
    t = r['tekst']
    if not t: continue
    if t in first:
        o = first[t]
        r['same_as'] = o['xws'] if keycount[o['xws']] == 1 else o['typ'] + ':' + o['xws']
    else:
        first[t] = r

# ---- zapis ----
cnt = {}
for plik in ORDER:
    rs = [r for p, r in rows if p == plik]
    cnt[plik] = rs
    with open(os.path.join(OUT, plik + '.csv'), 'w', encoding='utf-8', newline='') as f:
        w = csv.DictWriter(f, fieldnames=COLS, lineterminator='\n')
        w.writeheader()
        w.writerows(rs)

unused = sorted(set(P11) - used11)
total = sum(len(v) for v in cnt.values())
print({k: len(v) for k, v in cnt.items()}, total)
print('P11 nieprzypisane:', unused)
