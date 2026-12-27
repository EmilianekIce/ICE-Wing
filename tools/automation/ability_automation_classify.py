# Klasyfikacja 264 kart FlyCasual z operacjami na zetonach (P.11). Uruchamiac z korzenia repo:
#   python -I classify.py <dump_list.txt> <out.csv> <out_summary.txt>
import csv, json, sys, re
from collections import Counter

# ---- pomocnicze do zapisu propozycji abilities.json (szkic v2) ----
def tok(on, t, d): return {"on": on, "token": t, "delta": d}
def s(t, d): return tok("self", t, d)
def t(tk, d): return tok("target", tk, d)
def C(d): return {"card_charge": d}
def F(d): return {"force": d}
def SH(d): return {"shields": d}
def sF(d): return {"on": "self", "force": d}
def tF(d): return {"on": "target", "force": d}
def sSH(d): return {"on": "self", "shields": d}
def sC(d): return {"on": "self", "card_charge": d}
FLIP = {"on": "self", "flip": True}
def ct(t_, d): return {"token": t_, "delta": d}          # koszt (zawsze wlasny statek)
def T(who, r0, r1, arc=None, other=True):
    d = {"who": who, "other": other, "range": [r0, r1]}
    if arc: d["arc"] = arc
    return d
def A(label, when, cost=(), target=None, eff=(), opts=None, auto=False):
    d = {"label": label, "when": when}
    if cost: d["cost"] = list(cost)
    if target: d["target"] = target
    if eff: d["effects"] = list(eff)
    if opts: d["options"] = opts
    if auto: d["auto"] = True          # ROZSZERZENIE: skutek obowiazkowy (F3), brak w szkicu
    return d
GREEN = ["Focus", "Evade", "Calculate"]
RED_OR = ["Stress", "Strain", "Deplete", "Ion", "Jam", "Tractor", "Disarm"]   # bez namierzenia
def opt_xfer_from_target(types): return [[t(x, -1), s(x, 1)] for x in types]
def opt_xfer_to_target(types): return [[s(x, -1), t(x, 1)] for x in types]
def opt_self(types, d): return [[s(x, d)] for x in types]

# ---- klasyfikacja: idx -> (fala_bazowa, braki_twarde, braki_miekkie, may/must, [specy], uwaga) ----
# fala_bazowa: F1 wlasny statek (dzisiejsze ops, warianty jako osobne zdolnosci) | F2 cel (inny statek)
#              | F3 skutek obowiazkowy w momencie | D kosci/atak (12b.9, 12b) | M ruch/urzadzenie (14)
# braki twarde (karta = X): LOCK ACT MULTI UNLESS COND DMG COUNT CARDTOK OTHERCARD REPLACE RULE RELRANGE TWOTGT ATKFX
# braki miekkie (mieści sie, gracz pilnuje lub potrzebne drobne pole): WAR CTX ARCF ARC2 TRIG DUR TGTCOST FILTER
K = {}
def k(i, base, hard, soft, mm, specs, note=""):
    K[i] = (base, hard.split() if hard else [], soft.split() if soft else [], mm, specs, note)

k(0, "F1", "", "WAR", "may", [A("Stress: remove disarm", "TokenOrCardChanged", [ct("Stress", 1)], eff=[s("Disarm", -1)])])
k(1, "F2", "LOCK MULTI", "", "may", [], "przeniesienie wszystkich namierzen wroga z wielu statkow")
k(2, "D", "", "", "may", [A("Focus: cancel blank/focus", "DiceModification", [ct("Focus", -1)])], "anulowanie wynikow obroncy = DiceChange 12b.9")
k(3, "F3", "", "TRIG WAR", "must", [A("Hit: gain evade", "AttackEnd", eff=[s("Evade", 1)], auto=True)])
k(4, "F2", "", "CTX WAR", "may", [A("Charge: tractor", "TokenOrCardChanged", [C(-1)], T("any", 0, 2, "Front"), [t("Tractor", 1)])], "cel = statek, ktory dostal stres")
k(5, "F2", "", "CTX", "may", [A("Reinforce: evade to defender", "AttackDeclared", target=T("friendly", 0, 1),
    opts=[[s("ReinforceFore", -1), t("Evade", 1)], [s("ReinforceAft", -1), t("Evade", 1)]])], "cel = obronca")
k(6, "D", "", "CTX TGTCOST", "may", [], "inny statek wydaje twoje skupienia przy modyfikacji")
k(7, "F1", "ACT RULE", "", "may", [], "atak dodatkowy na inicjatywie 0 + rozbrojenie odroczone do planowania")
k(8, "F3", "", "TRIG WAR", "must", [A("Gain calculate", "AttackEnd", eff=[s("Calculate", 1)], auto=True)])
k(9, "F2", "", "FILTER", "may", [A("Transfer calculate", "EngagementStart", target=T("friendly", 1, 3), eff=[s("Calculate", -1), t("Calculate", 1)])], "cel z [Calculate] na pasku")
k(10, "F3", "", "TRIG WAR", "must+may", [A("Red maneuver: gain calculate", "AfterManeuver", eff=[s("Calculate", 1)], auto=True),
    A("Transfer stress", "EndPhase", target=T("any", 0, 1), eff=[s("Stress", -1), t("Stress", 1)])])
k(11, "F3", "", "TRIG CTX WAR", "must", [A("Attacker gains stress", "AttackEnd", target=T("enemy", 0, 3), eff=[t("Stress", 1)], auto=True)], "cel = atakujacy; warunek liczby kosci")
k(12, "F2", "UNLESS", "", "may", [], "cel wybiera: stres albo zdjecie zielonego")
k(13, "F2", "", "ARC2", "may", [A("Tractor", "EngagementStart", target=T("any", 0, 1, "Front"), eff=[t("Tractor", 1)])], "cel w Front i Single Turret jednoczesnie")
k(14, "F3", "MULTI DMG UNLESS", "", "must", [])
k(15, "F3", "MULTI", "", "must", [])
k(16, "M", "", "", "may", [], "obrot 90 st. za stres")
k(17, "F1", "", "WAR", "may", [A("Gain focus", "EngagementStart", eff=[s("Focus", 1)])], "wrog w zasiegu 0-1")
k(18, "F3", "", "TRIG CTX ARC2", "must", [A("Defender gains tractor", "AttackEnd", target=T("enemy", 0, 3, "SingleTurret"), eff=[t("Tractor", 1)], auto=True)])
k(19, "F2", "LOCK DMG", "", "may", [], "wydanie namierzenia, odsloniecie karty uszkodzen")
k(20, "D", "", "", "may", [A("Ion: cancel 1 hit", "NeutralizeResults", [ct("Ion", 1)])], "jest w abilities.json; anulowanie = DiceChange")
k(21, "F1", "ACT", "", "may", [A("Strain: recover charge", "ActionStep", [ct("Strain", 1)], eff=[sC(1)])], "druga zdolnosc: ladunek -> wykonanie akcji")
k(22, "F3", "", "TRIG WAR", "must", [A("Defender destroyed: gain stress", "AttackEnd", eff=[s("Stress", 1)], auto=True),
    A("Friendly destroyed: remove stress", "ShipDestroyed", eff=[s("Stress", -1)], auto=True)])
k(23, "F3", "", "TRIG WAR", "must", [A("Bullseye: gain focus", "EngagementStart", eff=[s("Focus", 1)], auto=True)])
k(24, "F2", "UNLESS", "", "may", [])
k(25, "D", "RELRANGE", "", "may", [], "cel w zasiegu 0-1 od obroncy; blokada modyfikacji kosci obrony")
k(26, "F2", "", "WAR", "may", [A("Strain target", "AfterManeuver", target=T("any", 0, 1, "SingleTurret"), opts=[[t("Strain", 1)], [t("Strain", 2)]])], "2 zetony gdy uszkodzony")
k(28, "F1", "", "", "may", [A("Charge: keep reinforce", "EndPhase", [C(-1)], opts=[[s("ReinforceAft", 1)], [s("ReinforceFore", 1)]])], "jest w abilities.json")
k(27, "D", "DMG", "", "may", [], "obrazenie + anulowanie wszystkich wynikow")
k(29, "F3", "", "TRIG", "must", [A("Transfer 1 token", "EngagementStart", target=T("friendly", 0, 2), opts=opt_xfer_to_target(GREEN + RED_OR), auto=True)], "obowiazkowe z wyborem celu (okno wymagane przez karte)")
k(30, "F2", "", "", "may", [A("Deplete or strain", "SystemPhase", target=T("enemy", 0, 3, "Bullseye"), opts=[[t("Deplete", 1)], [t("Strain", 1)]])])
k(31, "D", "", "DUR", "may", [A("Charge+stress: focus mod", "EngagementStart", [C(-1), ct("Stress", 1)])], "modyfikacja do konca rundy")
k(32, "D", "", "", "may", [A("Strain: +1 attack die", "AttackDeclared", [ct("Strain", 1)])], "jest w abilities.json")
k(33, "F2", "", "", "may", [A("Remove stress", "EngagementStart", target=T("friendly", 0, 1, other=False), eff=[t("Stress", -1)])])
k(34, "D", "", "", "may", [A("Stress: +1 attack die", "AttackDeclared", [ct("Stress", 1)])], "jest w abilities.json")
k(35, "D", "LOCK", "", "may", [])
k(36, "F1", "", "WAR", "may", [A("Charge: remove red token", "ActionPerformed", [C(-1)], opts=opt_self(RED_OR, -1))], "po akcji boost")
k(37, "D", "", "CTX", "may", [], "wydanie wyniku kosci, odroczony strain obroncy")
k(38, "D", "LOCK", "", "may", [])
k(39, "M", "MULTI", "", "must", [], "statki, przez ktore przelecial")
k(40, "F1", "COUNT", "", "may", [], "dowolna liczba jam; skupienie za kazdy wrogi statek")
k(41, "D", "", "", "must", [])
k(42, "D", "", "", "may", [])
k(43, "D", "", "", "may", [], "rzut kosci poza atakiem (okno zdarzenia)")
k(44, "D", "LOCK", "", "may", [])
k(45, "F3", "", "TRIG", "must", [A("Transfer stress", "EngagementStart", target=T("friendly", 0, 2), eff=[s("Stress", -1), t("Stress", 1)], auto=True)])
k(46, "F2", "LOCK", "", "may", [], "przekazanie skupienia/uniku/namierzenia")
k(47, "M", "", "", "may", [], "obrot 180 st.")
k(48, "D", "", "", "may", [])
k(49, "D", "", "DUR", "may", [A("Focus: +1 defense die", "EngagementStart", [ct("Focus", -1)], T("friendly", 0, 1, other=False))], "kosc obrony do konca rundy")
k(50, "F1", "ACT", "", "may", [A("Bonus attack: gain deplete", "AttackEnd", eff=[s("Deplete", 1)])], "jest w abilities.json (tylko zeton)")
k(51, "F3", "MULTI", "", "must", [])
k(52, "D", "", "ARCF CTX", "may", [])
k(53, "F2", "", "ARCF", "may", [A("Transfer focus", "EngagementStart", target=T("friendly", 0, 3, "firing"), eff=[s("Focus", -1), t("Focus", 1)])])
k(54, "D", "", "WAR", "may", [], "przerzut przy przeszkodzie")
k(55, "F2", "", "CTX WAR", "may", [A("Force: focus or Force", "AfterManeuver", [F(-1)], T("friendly", 0, 3, other=False), opts=[[t("Focus", 1)], [tF(1)]])])
k(56, "F1", "", "WAR", "may", [A("Remove red token", "ActionPerformed", opts=opt_self(["Stress", "Strain", "Deplete", "Ion"], -1))], "jest w abilities.json (4 zdolnosci)")
k(57, "F2", "LOCK", "", "may", [])
k(58, "D", "LOCK", "", "may", [])
k(59, "D", "", "DUR CTX", "may", [], "wrog nie wydaje zetonow do konca fazy")
k(60, "F2", "", "", "may", [A("Friendly gains focus", "TokenOrCardChanged", target=T("friendly", 1, 3), eff=[t("Focus", 1)])])
k(61, "F2", "", "", "may", [A("Friendly gains focus", "TokenOrCardChanged", target=T("friendly", 1, 3), eff=[t("Focus", 1)])])
k(62, "D", "DMG", "", "may", [])
k(63, "D", "DMG", "", "may", [])
k(64, "F2", "", "CTX", "may", [A("Charge: jam defender", "AttackEnd", [C(-1)], T("enemy", 0, 3), [t("Jam", 1)]),
    A("Charge: jam attacker", "AttackEnd", [C(-1)], T("enemy", 0, 3), [t("Jam", 1)])])
k(65, "F2", "", "WAR", "may", [A("Transfer focus", "ActionPerformed", target=T("friendly", 1, 2), eff=[s("Focus", -1), t("Focus", 1)])])
k(66, "F2", "", "", "may", [A("Remove stress", "ActivationStart", target=T("friendly", 1, 3), eff=[t("Stress", -1)])])
k(67, "F3", "", "TRIG", "must", [A("Stress: gain calculate", "TokenOrCardChanged", eff=[s("Calculate", 1)], auto=True)])
k(68, "F3", "MULTI", "", "must", [])
for i in (69, 72, 74):
    k(i, "F1", "", "WAR", "may", [A("Force: remove stress", "AfterManeuver", [F(-1)], eff=[s("Stress", -1)])])
k(70, "F3", "", "TRIG WAR", "must", [A("Rear arc: gain calculate", "EngagementStart", eff=[s("Calculate", 1)], auto=True)])
k(71, "D", "", "", "may", [A("+1 attack die: gain deplete", "AttackDeclared", [ct("Deplete", 1)])], "jest w abilities.json")
for i in (73, 75):
    k(i, "F2", "", "CTX", "may", [A("Force: focus", "TokenOrCardChanged", [F(-1)], T("friendly", 0, 2), [t("Focus", 1)])])
k(76, "F2", "", "CTX WAR FILTER", "may", [A("Force: focus", "AfterManeuver", [F(-1)], T("friendly", 0, 3, other=False), [t("Focus", 1)])], "ty albo Anakin")
k(77, "F2", "LOCK ACT", "", "may", [])
k(78, "F2", "", "CTX WAR", "may", [A("Take token", "TokenOrCardChanged", target=T("friendly", 0, 3, "SingleTurret"), opts=opt_xfer_from_target(["Deplete", "Strain"]))])
k(79, "F1", "COND", "", "may", [], "stan Sickening Maneuver")
k(80, "F2", "COND", "", "must", [], "stan Decoyed")
k(81, "F2", "", "ARC2", "may", [A("Transfer green token", "AttackEnd", target=T("friendly", 1, 2, "Left"), opts=opt_xfer_to_target(GREEN))], "Left albo Right")
k(82, "F1", "", "WAR", "may", [A("Strain: remove stress", "AfterManeuver", [ct("Strain", 1)], eff=[s("Stress", -1)])])
k(83, "F2", "", "ARCF", "may", [A("Take green token", "AttackDeclared", target=T("any", 0, 1, "firing"), opts=opt_xfer_from_target(GREEN))])
k(84, "F2", "", "WAR", "may", [A("Copy green token", "AttackEnd", target=T("friendly", 0, 2, "FullRear"), opts=[[t(x, 1)] for x in GREEN])])
k(85, "F3", "UNLESS OTHERCARD", "", "must", [])
k(86, "D", "", "TGTCOST", "may", [])
k(87, "F2", "", "", "may", [A("Transfer evade", "ActionPerformed", target=T("friendly", 1, 1), eff=[s("Evade", -1), t("Evade", 1)])])
k(88, "M", "", "", "may", [])
k(89, "F3", "", "TRIG CTX WAR", "must", [A("Attacker gains deplete", "AttackEnd", target=T("enemy", 1, 1), eff=[t("Deplete", 1)], auto=True)])
k(90, "F1", "", "", "may", [A("Charge: focus or evade", "AttackEnd", [C(-1)], opts=opt_self(["Focus", "Evade"], 1))], "jest w abilities.json")
k(91, "F3", "RELRANGE", "", "must", [], "zasieg liczony od statku zagluszonego")
for i in (92, 93):
    k(i, "D", "", "", "may", [])
k(94, "F2", "", "WAR", "may", [A("Remove stress", "AfterManeuver", target=T("friendly", 0, 1, other=False), eff=[t("Stress", -1)])])
k(95, "F3", "", "TRIG", "must", [A("Shield lost: gain evade", "DamageDealt", eff=[s("Evade", 1)], auto=True)])
k(96, "F1", "", "WAR", "may", [A("Remove that stress", "TokenOrCardChanged", eff=[s("Stress", -1)])], "jest w abilities.json")
k(97, "M", "MULTI", "", "must", [], "urzadzenie")
for i in (98, 99):
    k(i, "D", "", "WAR", "may", [])
k(100, "F3", "", "TRIG WAR", "must", [A("Red maneuver: 2 focus", "AfterManeuver", eff=[s("Focus", 2)], auto=True)])
k(101, "D", "", "CTX", "may", [])
k(102, "F2", "COUNT", "WAR", "may", [], "zdjecie wszystkich zielonych zetonow celu")
k(103, "F1", "ACT", "", "may", [])
k(104, "F2", "ACT TWOTGT", "", "may", [])
k(105, "F2", "ACT", "", "may", [], "modyfikacja akcji koordynacji")
k(106, "D", "", "", "may", [A("Gain strain", "AttackDeclared", [ct("Strain", 1)])])
k(107, "F2", "", "CTX", "may", [A("3 charges: 2 ion", "TokenOrCardChanged", [C(-3)], T("enemy", 0, 3), [t("Ion", 2)])])
k(108, "F2", "", "ARCF", "may", [A("Take focus/evade", "EngagementStart", target=T("enemy", 0, 2, "firing"), opts=opt_xfer_from_target(["Focus", "Evade"]))])
k(109, "F2", "COUNT", "", "may", [], "wszystkie zielone zetony")
k(110, "F3", "COUNT", "", "must", [])
k(111, "F3", "", "TRIG WAR", "must", [A("Missed: gain evade", "AttackEnd", eff=[s("Evade", 1)], auto=True)])
k(112, "F1", "OTHERCARD", "", "may", [], "ladunek wybranego ulepszenia")
k(113, "F2", "", "CTX WAR", "may", [A("Charge: jam enemy", "AttackDeclared", [C(-1)], T("enemy", 0, 3), [t("Jam", 1)])])
k(114, "F2", "", "", "may", [A("Disarm: tractor", "AttackDeclared", [ct("Disarm", 1)], T("enemy", 1, 2, "Bullseye"), [t("Tractor", 1)])])
k(115, "F2", "", "CTX", "may", [A("2 charges: give red token", "AttackEnd", [C(-2)], T("enemy", 0, 3), opts=opt_xfer_to_target(RED_OR))])
k(116, "F3", "", "TRIG CTX WAR", "must", [A("Attacker gains stress", "AttackEnd", target=T("enemy", 0, 3), eff=[t("Stress", 1)], auto=True)])
k(117, "F1", "ACT", "", "may", [])
k(118, "F2", "", "WAR", "may", [A("Green+charge: stress", "AttackDeclared", [C(-1)], T("any", 0, 1), opts=[[s(x, -1), t("Stress", 1)] for x in GREEN])])
k(119, "F2", "LOCK", "", "may", [])
k(120, "F2", "", "", "may", [A("Take focus/evade", "EngagementStart", target=T("friendly", 0, 2), opts=opt_xfer_from_target(["Focus", "Evade"]))])
for i in (121, 122, 123):
    k(i, "D", "", "TGTCOST" if i == 123 else "", "may", [])
k(124, "F2", "COND", "", "must", [], "stan Fearful Prey")
k(125, "F2", "LOCK RULE", "", "may", [], "podglad tarczy przeciwnika")
k(126, "F3", "", "TRIG WAR", "must", [A("Bullseye: gain calculate", "EngagementStart", eff=[s("Calculate", 1)], auto=True)])
k(127, "F2", "", "WAR", "may", [A("Strain enemy", "AfterManeuver", target=T("enemy", 1, 1), opts=[[t("Strain", 1)], [t("Strain", 1), s("Stress", -1)]])])
k(128, "F2", "TWOTGT COUNT", "", "may", [])
k(129, "F1", "COND", "", "may", [], "tajne stany")
k(130, "F2", "", "CTX", "may", [A("Charge: strain for red", "ActivationStart", [C(-1)], T("friendly", 0, 2, other=False),
    opts=[[t("Strain", 1), t(x, -1)] for x in ["Strain", "Deplete", "Ion", "Jam", "Tractor", "Disarm"]])])
k(131, "F3", "LOCK", "CTX", "must", [], "namierzenie obroncy + strain w bullseye")
k(132, "F2", "", "", "may", [A("Take calculate", "AttackDeclared", target=T("friendly", 0, 1), eff=[t("Calculate", -1), s("Calculate", 1)])])
k(133, "F3", "", "TRIG WAR", "must", [A("Gain calculate", "ActionPerformed", eff=[s("Calculate", 1)], auto=True)])
k(134, "F1", "ACT", "", "may", [])
k(135, "F2", "DMG", "", "may", [], "naprawa karty uszkodzen celu")
k(136, "F2", "DMG", "", "may", [])
k(137, "F1", "ACT", "", "may", [A("Force: remove token", "AttackEnd", [F(-1)], opts=opt_self(["Evade", "Stress", "Strain", "Deplete", "Ion", "Jam", "Tractor", "Disarm"], -1))], "druga zdolnosc: Moc -> akcja")
k(138, "F1", "ACT", "", "may", [])
for i in (139, 140):
    k(i, "D", "", "", "may", [])
for i in (141, 142):
    k(i, "F2", "", "", "may", [A("Transfer calculate", "EngagementStart", target=T("friendly", 0, 3), eff=[s("Calculate", -1), t("Calculate", 1)])])
k(143, "F2", "LOCK COUNT", "", "may", [])
k(144, "F3", "ACT", "", "may+must", [A("Erratic: jam", "AfterManeuver", target=T("any", 0, 1), eff=[t("Jam", 1)], auto=True)], "strona A: ladunek -> czerwona akcja unik")
for i in (145, 146, 148, 149, 152):
    k(i, "F1", "", "WAR", "may", [A("Charge+disarm: shield", "DialRevealed", [C(-1), ct("Disarm", 1)], eff=[sSH(1)])])
k(147, "D", "", "", "may", [])
k(150, "F1", "DMG", "", "may", [], "naprawa / tarcza / usuniecie urzadzenia")
k(151, "F1", "", "WAR", "may", [A("Charge+shield: remove red", "EndPhase", [C(-1), SH(-1)], opts=opt_self(["Stress", "Strain", "Deplete", "Ion"], -1)),
    A("2 charges: shield, deplete", "EndPhase", [C(-2)], eff=[sSH(1), s("Deplete", 1)])])
k(153, "D", "LOCK", "", "may", [])
k(154, "F3", "", "TRIG WAR", "must", [A("Gain calculate", "AfterManeuver", eff=[s("Calculate", 1)], auto=True)])
for i in (155, 156, 157, 229, 263):
    k(i, "D", "", "", "must", [], "bron 12b.4: inflict ion/jam/tractor (CardAttack)")
k(158, "D", "LOCK", "", "may", [])
k(159, "D", "", "", "may", [A("2 charges: crits as ion", "AttackDeclared", [C(-2)])])
k(160, "M", "", "", "may", [])
k(161, "F3", "", "TRIG", "must", [A("Disarm or flip", "SystemPhase", opts=[[s("Disarm", 1)], [FLIP]], auto=True)], "SLAM na stronie A, flip przy 0 ladunkow")
k(162, "F1", "LOCK ACT", "", "may", [])
k(163, "F3", "COUNT", "", "must", [])
k(164, "D", "", "CTX", "must+may", [A("Attacker gains 2 stress", "ShipDestroyed", target=T("enemy", 0, 3), eff=[t("Stress", 2)], auto=True)])
k(165, "D", "CARDTOK", "", "may", [])
k(166, "F2", "", "WAR", "may", [A("Give token", "AttackDeclared", target=T("friendly", 1, 2), opts=opt_xfer_to_target(GREEN + RED_OR)),
    A("Receive token", "AttackDeclared", target=T("friendly", 1, 2), opts=opt_xfer_from_target(GREEN + RED_OR))])
k(167, "F1", "ACT COUNT", "", "may", [])
k(168, "D", "", "TRIG", "may+must", [A("After calculate: +1 calculate", "ActionPerformed", eff=[s("Calculate", 1)], auto=True)], "zgadywanie liczby = kosci")
k(169, "D", "", "TRIG", "may+must", [A("After calculate: +1 calculate", "ActionPerformed", eff=[s("Calculate", 1)], auto=True)])
k(170, "F3", "RULE", "TRIG", "must", [A("After calculate/coordinate: +1 calculate", "ActionPerformed", eff=[s("Calculate", 1)], auto=True)], "zasieg koordynacji")
k(171, "D", "", "", "may", [])
k(172, "F3", "MULTI", "", "must", [])
k(173, "F3", "", "TRIG CTX", "may+must", [A("Force: attacker stress", "AttackEnd", [F(-1)], T("enemy", 0, 2), [t("Stress", 1)]),
    A("Sidious: stress + focus/Force", "ActionPerformed", target=T("friendly", 0, 3), opts=[[t("Stress", 1), t("Focus", 1)], [t("Stress", 1), tF(1)]], auto=True)])
k(174, "F1", "", "WAR", "may", [A("Gain focus", "ActionPerformed", eff=[s("Focus", 1)])])
k(175, "F1", "DMG", "", "may", [])
k(176, "M", "", "", "may", [])
k(177, "D", "DMG", "", "may+must", [])
k(178, "D", "", "", "must+may", [A("Setup: 2 stress", "GameSetup", target=T("enemy", 0, 9), eff=[t("Stress", 2)], auto=True)], "dowolny zasieg (w szkicu brak 'bez limitu', tu 0-9)")
k(179, "F2", "UNLESS DMG", "", "may", [])
k(180, "F1", "CARDTOK", "", "may", [])
k(181, "D", "LOCK", "", "may", [])
k(182, "F2", "COND", "", "may", [])
k(183, "F3", "COUNT", "", "must", [])
k(184, "F3", "DMG RULE", "", "must", [])
k(185, "F2", "ACT TWOTGT", "", "may", [])
k(186, "D", "LOCK", "", "may", [])
k(187, "F2", "", "REPLACE_SOFT CTX", "may", [A("Focus -> evade", "TokenOrCardChanged", target=T("friendly", 0, 3, other=False), eff=[t("Focus", -1), t("Evade", 1)])], "zamiana zamiast; przyblizenie po fakcie")
k(188, "F2", "", "", "may", [A("Calculate + stress", "SystemPhase", target=T("friendly", 0, 3, other=False), eff=[t("Calculate", 1), t("Stress", 1)])])
k(189, "F2", "", "CTX WAR", "may", [A("Force: remove stress", "AfterManeuver", [F(-1)], T("friendly", 0, 2, other=False), [t("Stress", -1)])])
k(190, "F3", "COUNT", "", "must", [])
k(191, "D", "UNLESS", "", "may", [], "rzut 2 kosci obrony poza atakiem; przeciwnik wybiera przy pustych")
k(192, "D", "", "TGTCOST", "may", [])
k(193, "F1", "", "WAR", "may", [A("Stress: recover Force", "DamageDealt", [ct("Stress", 1)], eff=[sF(1)])])
k(194, "F2", "", "WAR", "may", [A("Transfer calculate/focus", "ActivationStart", target=T("friendly", 1, 2), opts=opt_xfer_to_target(["Calculate", "Focus"]))])
k(195, "F3", "", "TRIG", "must", [A("After focus: +1 focus", "ActionPerformed", eff=[s("Focus", 1)], auto=True)])
k(196, "F2", "", "CTX WAR", "may", [A("Stress: extra token", "TokenOrCardChanged", [ct("Stress", 1)], T("enemy", 0, 1, "Front"), opts=[[t(x, 1)] for x in RED_OR])])
k(197, "F2", "DMG", "ARC2", "may", [], "opcja naprawy karty uszkodzen")
k(198, "D", "", "", "may", [A("Red action: gain strain", "ActionPerformed", [ct("Strain", 1)])])
k(199, "M", "CARDTOK", "", "may", [])
k(200, "F1", "COND", "", "may", [])
k(201, "F2", "UNLESS", "", "may", [])
k(202, "D", "", "", "may", [])
for i in (203, 204, 205, 206, 207):
    k(i, "M", "", "", "may", [], "urzadzenie (etap 14)")
k(208, "F1", "RULE", "", "may", [], "inicjatywa 7 w tej fazie")
k(209, "F1", "", "WAR", "may", [A("Deplete: recover Force", "EngagementStart", [ct("Deplete", 1)], eff=[sF(1)])])
k(210, "M", "ACT", "", "may", [])
k(211, "F1", "", "WAR", "may", [A("Strain: recover Force", "EngagementStart", [ct("Strain", 1)], eff=[sF(1)])])
k(212, "F3", "ACT", "", "must", [], "atak dodatkowy")
k(213, "D", "MULTI ACT", "", "may", [])
k(214, "F3", "", "TRIG CTX WAR", "must", [A("Defender gains strain", "AttackEnd", target=T("enemy", 0, 3), eff=[t("Strain", 1)], auto=True)])
k(215, "D", "", "ARCF", "may", [A("Friendly gains strain", "EngagementStart", target=T("friendly", 0, 3, "firing"), eff=[t("Strain", 1)])])
k(216, "D", "UNLESS", "", "must", [], "obronca wybiera, ktory zeton zdejmuje")
k(217, "F2", "COUNT MULTI", "", "may", [])
k(218, "D", "", "", "may", [A("Disarm: recover charge", "SystemPhase", [ct("Disarm", 1)], eff=[sC(1)])])
k(219, "D", "UNLESS DMG", "", "may", [])
k(220, "F2", "LOCK", "", "may", [])
k(221, "F1", "CARDTOK REPLACE", "", "may+must", [])
k(222, "M", "", "", "may", [], "maskowanie i rzut przy planowaniu")
k(223, "F3", "", "TRIG CTX", "must", [A("Lose charge: jam", "TokenOrCardChanged", [C(-1)], T("any", 0, 9), [t("Jam", 1)], auto=True)], "bez limitu zasiegu")
k(224, "F1", "MULTI DMG", "", "may", [])
k(225, "M", "", "", "may", [])
k(226, "F3", "COUNT", "", "may+must", [A("Charge: 3 calculate", "SystemPhase", [C(-1)], eff=[s("Calculate", 3)])], "druga czesc: strain za kazdy zdjety zielony")
k(227, "M", "", "", "may", [])
k(228, "D", "", "", "may", [])
k(230, "D", "ATKFX DMG", "", "must", [], "skutek trafienia spoza wzorca inflict")
k(231, "F3", "RULE", "TRIG", "must+may", [], "SLAM niedostepny bez ladunku")
k(232, "F1", "DMG", "", "may", [])
k(233, "F1", "ACT", "", "may", [], "kolor akcji")
k(234, "M", "OTHERCARD", "", "may", [])
k(235, "F2", "REPLACE DMG", "", "may", [])
k(236, "F2", "LOCK", "", "may", [])
k(237, "D", "UNLESS", "", "may", [])
k(238, "F2", "LOCK", "", "may", [])
k(239, "F3", "MULTI", "", "must", [])
k(240, "D", "", "", "may", [])
k(241, "M", "", "", "must", [])
k(242, "F1", "OTHERCARD", "", "may", [])
k(243, "D", "", "", "may", [])
k(244, "F2", "", "WAR", "may", [A("Transfer tractor", "ActivationStart", target=T("any", 0, 1, "SingleTurret"), eff=[s("Tractor", -1), t("Tractor", 1)])])
k(245, "F1", "", "WAR", "may", [A("Gain tractor", "BeforeManeuver", eff=[s("Tractor", 1)])], "warunek: przeszkoda w zasiegu 0-1")
k(246, "M", "ACT", "", "may", [])
k(247, "F2", "", "WAR", "may", [A("Strain enemy", "AfterManeuver", target=T("enemy", 1, 2, "Front"), eff=[t("Strain", 1)])])
k(248, "D", "", "CTX", "may", [A("Charge: attacker strain", "AttackEnd", [C(-1)], T("enemy", 0, 3), [t("Strain", 1)])])
k(249, "F3", "UNLESS DMG RULE", "", "must", [])
k(250, "F2", "", "WAR", "may", [A("Strain moved-through", "AfterManeuver", target=T("enemy", 0, 0), opts=[[t("Strain", 1)], [t("Strain", 1), s("Strain", 1)]])])
k(251, "D", "", "", "may+must", [], "statek zaslaniajacy atak + anulowanie wyniku")
k(252, "F1", "OTHERCARD", "", "may", [])
k(253, "D", "", "", "may", [])
k(254, "F3", "CARDTOK RULE", "", "must", [])
k(255, "F2", "LOCK ACT", "", "may", [])
k(256, "F1", "REPLACE", "", "may", [A("Charge+disarm: shield", "SystemPhase", [C(-1), ct("Disarm", 1)], eff=[sSH(1)])], "druga zdolnosc: zamiana zetonu na stres")
k(257, "F3", "UNLESS LOCK", "", "must", [])
k(258, "F3", "MULTI RULE", "", "may+must", [])
k(259, "M", "RULE", "", "must", [], "maskowanie")
k(260, "F3", "RULE", "TRIG", "must+may", [], "SLAM niedostepny bez ladunku")
k(261, "F1", "", "WAR", "may", [A("2 charges: focus or evade", "DialRevealed", [C(-2)], opts=opt_self(["Focus", "Evade"], 1))])
k(262, "M", "", "", "may", [A("Decloak: jam", "ActionPerformed", target=T("enemy", 0, 3, "Bullseye"), eff=[t("Jam", 1)])], "maskowanie w Setup")

HARD_DESC = {
 "LOCK": "operacja na namierzeniu (wydanie, przeniesienie, zdobycie) - AbilityOp::Token wyklucza Lock",
 "ACT": "wykonanie akcji lub ataku dodatkowego, zmiana koloru/zakresu akcji",
 "MULTI": "wiele celow naraz ('each ship at range...'), zbior wyznaczany przez silnik",
 "UNLESS": "decyzja przeciwnika ('unless it chooses', 'attacker chooses', obronca wybiera zeton)",
 "COND": "karta stanu (condition), takze tajna",
 "DMG": "obrazenia, naprawa albo odsloniecie karty uszkodzen",
 "COUNT": "liczba zalezna od stanu ('all', 'for each', 'any number', 'same number')",
 "CARDTOK": "zetony lezace na karcie ulepszenia",
 "OTHERCARD": "ladunek innej karty niz ta (wybrane ulepszenie, karta statku)",
 "REPLACE": "zastapienie zdarzenia ('instead', 'before you would gain')",
 "RULE": "trwala zmiana zasady (dostepnosc akcji, inicjatywa, podglad tarczy, zasieg koordynacji)",
 "RELRANGE": "zasieg celu liczony od innego statku niz zrodlo",
 "TWOTGT": "dwa rozne cele w jednej zdolnosci",
 "ATKFX": "skutek trafienia broni spoza wzorca 12b (inflict)",
}
SOFT_DESC = {
 "WAR": "warunek stanu (np. 'if you are not stressed') - gracz pilnuje, opis w note",
 "CTX": "cel z kontekstu zdarzenia (atakujacy, obronca, statek ktory dostal zeton) - gracz wskazuje, silnik sprawdza tylko zasieg/strone",
 "ARCF": "luk 'firing arc' (dowolny luk ataku statku) - w TargetSpec jest jeden ArcKind",
 "ARC2": "dwa luki naraz lub alternatywa lukow",
 "TRIG": "skutek obowiazkowy w momencie - w szkicu brak pola wyzwalacza (tu 'auto')",
 "DUR": "skutek trwajacy do konca rundy/fazy (dotyczy kosci, 12b.9)",
 "TGTCOST": "koszt placony zetonem innego statku",
 "FILTER": "filtr celu po cechach (pasek akcji, nazwa pilota)",
 "REPLACE_SOFT": "zamiana 'instead' przyblizona skutkiem po fakcie",
}

def main():
    lst, out_csv, out_sum = sys.argv[1:4]
    rows = []
    for blk in open(lst, encoding="utf-8").read().split("\n#")[0:]:
        blk = blk.lstrip("#")
        head, txt, fc = blk.split("\n")[0], "", ""
        lines = blk.split("\n")
        m = re.match(r"(\d+) (\S*) (pilot|upgrade) (.*?) XWA=(\w+)", head)
        i = int(m.group(1))
        txt = "\n".join(lines[1:-1]).strip()
        txt = re.sub(r"^T: ", "", txt).replace("\n", " ")
        rows.append((i, m.group(2), m.group(3), m.group(5) == "True", txt))
    assert len(rows) == 264, len(rows)
    missing = [i for i, *_ in rows if i not in K]
    assert not missing, missing
    fcr = [x for x in csv.DictReader(open("docs/flycasual-cards.csv", encoding="utf-8")) if x["ops_token"] and x["type"] in ("pilot", "upgrade")]
    out = []
    for i, xws, typ, xwa, txt in rows:
        base, hard, soft, mm, specs, note = K[i]
        fala = "X" if hard else base
        need = []
        for sp in specs:
            p = []
            if sp.get("target"):
                tg = sp["target"]
                p.append(f"cel {tg['who']}{'' if tg['other'] else '+ty'} {tg['range'][0]}-{tg['range'][1]}" + (f" {tg['arc']}" if tg.get('arc') else ""))
            if sp.get("options"):
                p.append(f"wybor {len(sp['options'])}")
            p.append(sp["when"])
            if sp.get("auto"):
                p.append("auto")
            need.append(", ".join(p))
        out.append({
            "fc_idx": i, "xws": xws, "typ": typ, "xwa": "tak" if xwa else "nie",
            "fala": fala if xwa else "-", "fala_bazowa": base, "may_must": mm,
            "braki_twarde": " ".join(hard), "braki_miekkie": " ".join(soft),
            "elementy_v2": " | ".join(need), "uwaga": note,
            "zrodlo": "flycasual:" + fcr[i]["file"], "abilities_json": json.dumps({"abilities": specs}, ensure_ascii=False, separators=(",", ":")) if specs else "",
            "tekst": txt, "stan": "",
        })
    with open(out_csv, "w", encoding="utf-8", newline="") as f:
        w = csv.DictWriter(f, fieldnames=list(out[0].keys()))
        w.writeheader(); w.writerows(out)
    x = [r for r in out if r["xwa"] == "tak"]
    S = []
    S.append(f"wiersze {len(out)}, XWA {len(x)}, poza XWA {len(out)-len(x)}: " + ", ".join(r['xws'] for r in out if r['xwa']=='nie'))
    S.append("fala: " + str(sorted(Counter(r["fala"] for r in x).items())))
    S.append("fala_bazowa: " + str(sorted(Counter(r["fala_bazowa"] for r in x).items())))
    for b in ("F1", "F2", "F3", "D", "M"):
        g = [r for r in x if r["fala_bazowa"] == b]; gx = [r for r in g if r["fala"] == "X"]
        S.append(f"  baza {b}: {len(g)}, X {len(gx)}")
    f12 = [r for r in x if r["fala_bazowa"] in ("F1", "F2")]
    f12x = [r for r in f12 if r["fala"] == "X"]
    S.append(f"F1+F2 baza: {len(f12)}, X: {len(f12x)} = {100*len(f12x)/len(f12):.1f}%")
    soft_only = [r for r in f12 if r["fala"] != "X" and r["braki_miekkie"]]
    S.append(f"F1+F2 mieszczace sie, ale z brakiem miekkim: {len(soft_only)}")
    S.append(f"wszystkie XWA X: {sum(r['fala']=='X' for r in x)} = {100*sum(r['fala']=='X' for r in x)/len(x):.1f}%")
    hc = Counter(c for r in x for c in r["braki_twarde"].split())
    S.append("braki twarde (liczba kart XWA): " + str(hc.most_common()))
    hc12 = Counter(c for r in f12 for c in r["braki_twarde"].split())
    S.append("braki twarde w F1+F2: " + str(hc12.most_common()))
    sc = Counter(c for r in x for c in r["braki_miekkie"].split())
    S.append("braki miekkie: " + str(sc.most_common()))
    sole = Counter(r["braki_twarde"] for r in x if len(r["braki_twarde"].split()) == 1)
    S.append("X z jedynym brakiem: " + str(sole.most_common()))
    S.append("may_must: " + str(Counter(r["may_must"] for r in x).most_common()))
    for b in ("F1", "F2"):
        S.append(f"X w bazie {b}: " + ", ".join(f"{r['xws']}({r['braki_twarde']})" for r in f12x if r['fala_bazowa'] == b))
    for b in ("F3", "D", "M"):
        S.append(f"X w bazie {b}: " + ", ".join(f"{r['xws']}({r['braki_twarde']})" for r in x if r['fala_bazowa'] == b and r['fala'] == 'X'))
    for f_ in ("F1", "F2", "F3", "D", "M"):
        S.append(f"fala {f_}: " + ", ".join(r['xws'] for r in x if r['fala'] == f_))
    open(out_sum, "w", encoding="utf-8").write("\n".join(S) + "\n")
    print("\n".join(S))

main()
