# P.14.0 krok 2: klasyfikacja docs\automation\pilots-b.csv (piloci Scum, Resistance, Separatist, First Order).
# Uruchomienie z korzenia repo: python -I tools/automation\classify_pilots_b.py
# Wypelnia kolumny klasa, potrzeby, zdarzenia, etap_silnika, fala; powod S/N i uwagi dopisuje do `uwaga` po " | krok2: ".
# Wiersze z same_as zostaja bez zmian (dziedzicza). Ponowne uruchomienie daje ten sam plik.
#
# Slownik wg PLAN.md P-D14 pkt 3. Skroty w `potrzeby`: When:, Step:, Cost:, Cond:, Num:, Target (TargetSpec),
# Passive:<Hook>, NEW:<nazwa> (pojecie spoza P-D14). `zdarzenia`: Ev:<Ev>, Window:<okno>, Phase(..), Hook:<Hook>.
# Etap: P.13.1..P.13.5, 13 (przeszkody, najechania, rozstawienie), 14 (ruch, urzadzenia), 15.
# Fala: D wg najpozniejszego etapu (P.13.1=W1, P.13.2=W2, P.13.3=W3, P.13.4=W4, 13=W5, 14 ruch=W6, 14 urzadzenia=W7);
# S = W8; N bez etapu i fali.
import csv
import os
import sys

PATH = os.path.join("docs", "automation", "pilots-b.csv")
MARK = " | krok2: "

FALA = {"P.13.1": "W1", "P.13.2": "W2", "P.13.3": "W3", "P.13.4": "W4", "13": "W5", "14": "W6", "14d": "W7"}

# xws: (klasa, etap, potrzeby, zdarzenia, uwaga)   etap "14d" = etap 14 urzadzenia (fala W7); fala S zawsze W8.
# Dla S etap = najpozniejszy z P.13.5 i tego, czego wymaga reszta karty.
T = {
    "066": ("D", "P.13.2", "When:Event;Cost:Token(Calculate);Step:GrantAction(Any)", "Ev:Defended", ""),
    "4lom": ("D", "P.13.1", "When:Event;Mode:Must;Cond:Maneuver(red,full);Step:Gain;When:Phase;Target(any,0-1);Step:Transfer(Stress)", "Ev:ManeuverExecuted;Phase(End,Start)", ""),
    "aftabackbar": ("D", "P.13.1", "When:Event x2;Cond:Maneuver(red);NEW:Cond::Maneuver.kind(basic);Cond:HasToken(Stress,=,1);Step:Gain(Strain);Step:Remove(Stress);Cond:EvAction(P.13.0)", "Ev:ManeuverExecuted;Ev:ActionPerformed", "czerwona akcja: warunek na rodzaj/kolor akcji z momentu (Cond::EvAction, dodatek P.13.0)"),
    "agentterex": ("S", "15", "When:Setup;NEW:Step::ReassignUpgrade;End of Game", "Ev:Setup;koniec gry", "S: przepina ulepszenia [Illicit] na inne statki w Setup i oddaje je na koniec gry (zmiana eskadry, nie krok slownika)"),
    "agenttierny": ("D", "P.13.2", "When:Setup;Mode:Must;Target(enemy);Step:Condition(Assign,brokentrust)", "Setup", ""),
    "ahhav": ("D", "P.13.4", "Passive:AttackDice;Passive:DefenseDice;NEW:Cond::SizeCmp(porownanie z Attacker/Defender)", "Hook:AttackDice;Hook:DefenseDice", "Cond::Size(ShipRef, ShipSize) nie porownuje dwoch statkow"),
    "arlizhadrassian": ("D", "P.13.3", "When:Window;Cond:Damaged;Cond:Attack(arc Front);Step:DiceChange(Focus->Crit);Mode:Must;Step:DiceChange(Focus->Blank);NEW:Cond::Attack.arc", "Window:ModifyAttackDice;Window:ModifyDefenseDice", "druga czesc obowiazkowa (Must w oknie kosci obroncy)"),
    "asajjventress": ("D", "P.13.2", "When:Phase;Target(enemy,0-2,arc Turret);Cost:Force;Step:ChooseBy(Target,[Cost Token(Green)],[Gain Stress])", "Phase(Engagement,Start)", "P-D14 pkt 12"),
    "aurrasing": ("S", "P.13.5", "When:Window;Cost:Force;Target x2(enemy,0-1);Step:Special", "Window:BeforeEngage", "S: wymiana dowolnej liczby zetonow miedzy dwoma celami (P-D14 pkt 12)"),
    "avenger": ("D", "P.13.2", "When:Event;Subject:Friendly(other);Step:GrantAction(Any,even_stressed)", "Ev:ShipDestroyed", ""),
    "backdraft": ("D", "P.13.4", "Passive:AttackDice;Cond:Attack(weapon Primary);NEW:Cond::Attack.arc(Turret);Cond:InArc(Defender,Rear)", "Hook:AttackDice", ""),
    "baktoidprototype": ("D", "P.13.4", "Passive;NEW:Hook::IgnoreAttackRequirement;NEW:Cond::LockedBy(friendly,Defender);NEW:Cond::HasShipAbility", "Hook:IgnoreAttackRequirement", "May w ataku: pominiecie wymagania focus/calculate/lock broni specjalnej"),
    "baktoidprototype-siegeofcoruscant": ("D", "P.13.4", "Passive;NEW:Hook::IgnoreAttackRequirement;NEW:Cond::LockedBy(friendly,Defender);NEW:Cond::HasShipAbility", "Hook:IgnoreAttackRequirement", "tekst prawie jak baktoidprototype (the/that), bez same_as"),
    "bb8": ("D", "14", "When:Phase;Step:GrantAction(Kinds(BarrelRoll,Boost),color Red)", "Phase(System,During)", "GrantAction z ruchem wymaga etapu 14"),
    "benteene": ("D", "P.13.2", "When:Event;Mode:Must;Cond:InArc(Defender,Turret);Step:Condition(Assign,rattled,Defender)", "Ev:AttackEnd", ""),
    "berwerkret": ("D", "P.13.3", "When:Event;Cond:Attack(hit);Step:ForEach(Friendly,HasAction Calculate,LockedBy);Step:May;Step:GrantAction(Kinds(Calculate),Red);NEW:Cond::LockedBy", "Ev:AttackHit", "akcje klikaja wlasciciele statkow (ten sam gracz)"),
    "blackout": ("D", "P.13.3", "When:Window;Mode:Must;Cond:Attack(obstructed);Step:DefenseDiceMod(-2)", "Window:BeforeAttackRoll", "przeslona przeszkoda: Cond::Attack.obstructed (zalozenie: liczone juz w 12b)"),
    "bobafett": ("D", "P.13.3", "When:Window x2;Step:DiceReroll(Count enemy 0-1);Step:DiceReroll(max Num)", "Window:ModifyAttackDice;Window:ModifyDefenseDice", ""),
    "bobafett-armedanddangerous": ("D", "P.13.3", "When:Event;Subject:Friendly(other);Cond:CanPay(LockOn(EvOther));Step:BonusAttack(target EvOther)", "Ev:Defended", ""),
    "bobafett-firesprayclasspatrolcraft": ("D", "P.13.3", "When:Window;Cond:Count(Friendly other 0-2)=0;Step:DiceChange(Blank->Focus)", "Window:ModifyDefenseDice", ""),
    "bokatankryze-armedanddangerous": ("D", "P.13.3", "When:Window;Cond:Range(This,Defender,0,1);Step:DiceReroll(1)", "Window:ModifyAttackDice", "w abilities.json not_ported (mod mial opcje talon)"),
    "bokatankryze-separatistalliance": ("D", "P.13.1", "When:Window;Cond:Range(This,aktywowany,0,2);Cost:Charge;Step:May(Gain Strain,Remove non-stress red/orange)", "Window:BeforeActivate", "zalozenie: okno BeforeActivate dowolnego przyjaznego statku daje ShipRef aktywowanego (Ev)"),
    "bombardmentdrone": ("D", "14d", "Hook urzadzen etapu 14 (drop->launch)", "Hook:DropAsLaunch(etap 14)", ""),
    "bossk": ("D", "P.13.3", "When:Window;Cond:Attack(weapon Primary);Cost:DieResult(Crit,1);Step:DiceAdd(Hit)x2;NEW:Window::AfterNeutralize", "Window:AfterNeutralize", ""),
    "bossk-armedanddangerous": ("D", "P.13.3", "When:Window;Cost:DieResult(Crit,1);Step:DiceAdd(Hit)x2;NEW:Window::AfterNeutralize", "Window:AfterNeutralize", ""),
    "breach": ("D", "14", "When:Event x2;NEW:Cond::MovedThrough;Step:Lock(Acquire);Cond:EvAction(Boost)", "Ev:ManeuverExecuted;Ev:ActionPerformed", "przelot przez statek = geometria toru (etap 13); boost jako moment akcji: etap 14"),
    "cadbane": ("D", "P.13.3", "When:Event;Cond:Attack(hit);Cost:Charge(2);Step:Transfer(This->Defender,non-lock red/orange)", "Ev:AttackHit", ""),
    "cadbane-separatistalliance": ("D", "P.13.2", "When:Event;Subject:Any(other,0-3);Cond:Phase(Engagement);Cost:Charge;Step:GrantAction(Any,even_stressed)", "Ev:ShipDestroyed", ""),
    "caithrenalli": ("D", "13", "When:Event;Cond:Maneuver(full);NEW:Cond::MovedThrough(friendly);Step:GrantAction(Kinds(Evade))", "Ev:ManeuverExecuted", ""),
    "captaincardinal": ("D", "P.13.3", "When:Window x2;Cond:Counter(Charge,>=,1);Cond:Range(1-2);Num:Initiative(P.13.0);Step:DiceReroll(Focus);NEW:Step::DiceReroll.face;When:Event;Mode:Must;Step:Lose(Charge)", "Window:ModifyAttackDice;Window:ModifyDefenseDice;Ev:ShipDestroyed", "przerzut klika wlasciciel statku-uczestnika (ten sam gracz)"),
    "captainjostero": ("D", "P.13.3", "When:Event;Subject:Enemy;Cond:Not(Is(Ev,Defender));Step:BonusAttack(target Ev)", "Ev:DamageSuffered", ""),
    "captainnym": ("S", "14d", "When:Event;Cost:Charge;Step:Special(zapobiega detonacji);Passive:DefenseDice;Cond:obstructed by device", "Ev:Detonated(przed);Hook:DefenseDice", "S: zastapienie detonacji urzadzenia (ReplaceEvent tylko dla TokenGained); przeslona przez bombe/mine z etapu 14"),
    "captainphasma": ("D", "P.13.3", "When:Window;Mode:Must;Target(friendly other 0-1);Step:Damage(Target);Step:DiceCancel;NEW:Window::AfterNeutralize", "Window:AfterNeutralize", "Must z wyborem celu i rodzaju (hit/crit) jako obowiazek"),
    "captainsear": ("D", "P.13.3", "When:Window;Cond:Side(Attacker,Friendly);Cond:Range(0-3);Cond:Attack(weapon Primary);Cond:InArc(Attacker,Defender,Bullseye);Cost:TokenOf(Attacker,Calculate);Step:DiceCancel(Evade,1)", "Window:ModifyAttackDice", ""),
    "captainseevor": ("D", "P.13.3", "When:Window x2;Cond:Not(InArc(enemy,This,Bullseye));Cost:Charge;Step:Gain(enemy,Jam)", "Window:BeforeAttackRoll", "atak i obrona jako dwie zdolnosci (Attacker/Defender)"),
    "cat": ("D", "14d", "Passive:AttackDice;Cond:Attack(Primary);NEW:Cond::DeviceInRange(friendly,0-1 od Defender)", "Hook:AttackDice", "urzadzenia na stole: etap 14"),
    "chertek": ("D", "P.13.3", "When:Window;Cond:Attack(Primary);Cond:HasToken(Defender,Tractor);Step:DiceReroll(2)", "Window:ModifyAttackDice", "tractored = HasToken(Tractor) (zalozenie)"),
    "chewbacca-scavengedyt1300": ("D", "P.13.3", "When:Event;Subject:Friendly(0-3);Step:GrantAction(Any);Step:May(BonusAttack)", "Ev:ShipDestroyed", "\"before that ship is removed\": moment przed usunieciem (zalozenie: ShipDestroyed przed zdjeciem)"),
    "commandermalarus": ("D", "P.13.3", "When:Phase;Cost:Charge;Step:Gain(Stress);Step:CardToken(Place);When:Window x2;Cond:CardTokens(>=1);Step:DiceChange(all Focus->Evade|Hit);When:Phase(End);Step:CardToken(ReleaseAll)", "Phase(Engagement,Start);Window:ModifyAttackDice;Window:ModifyDefenseDice;Phase(End)", "trwanie do konca rundy przez zeton na karcie"),
    "commandermalarus-xiclasslightshuttle": ("D", "P.13.3", "When:Window;Mode:Must;Cond:Side(Attacker,Friendly);Cond:Range(0-2);Cond:Attack(Primary);Cond:Rolled(Blank,>=,1);Step:Gain(Attacker,Strain);Step:DiceReroll(Blank);NEW:Step::DiceReroll.face", "Window:ModifyAttackDice", "\"before the Modify Dice step\" = poczatek okna modyfikacji (zalozenie)"),
    "constablezuvio": ("D", "14d", "Hook urzadzen etapu 14 (drop->launch 1 straight)", "Hook:DropAsLaunch(etap 14)", ""),
    "coruskapellim": ("D", "P.13.1", "When:Window;Target(any,0-1,arc Firing);Step:Transfer(Target->This,Green)", "Window:BeforeEngage", ""),
    "countdooku": ("D", "P.13.3", "When:Event;Cond:InArc(This,EvOther,Firing);Cost:Force;Step:Remove(blue/red);When:Event;Cond:Attack(hit);Cost:Force;Step:GrantAction(Any)", "Ev:Defended;Ev:AttackHit", ""),
    "countdooku-siegeofcoruscant": ("S", "P.13.5", "When:Window;Cond:Counter(Force,pelne);Cost:Force;Step:Special(nazwanie wyniku, wymuszona zmiana kosci)", "Window:BeforeAttackRoll", "S: nazwanie wyniku przed rzutem i wymuszona zmiana kosci dowolnego statku po rzucie"),
    "covanell": ("D", "P.13.4", "Passive:AttackDice;Passive:DefenseDice;Cond:Attack(Primary);NEW:Cond::RevealedManeuver(color red)", "Hook:AttackDice;Hook:DefenseDice", ""),
    "dacebonearm": ("D", "P.13.1", "When:Event;Subject:Enemy(0-3);Cond:EvToken(Ion);Cost:Charge(3);Step:Gain(Ev,Ion,2)", "Ev:TokenGained", ""),
    "dalanoberos": ("D", "P.13.1", "When:Phase;Target(any,arc Bullseye,cond Counter(Shield)>0);Cost:Charge;Step:Lose(Target,Shield);Step:Recover(This,Shield)", "Phase(Engagement,Start)", ""),
    "dalanoberos-starviperclassattackplatform": ("D", "14", "When:Event;Cond:Maneuver(full);Step:Gain(Stress);Step:Rotate(90)", "Ev:ManeuverExecuted", "obrot statku: Step::Rotate etapu 14"),
    "darthmaul": ("D", "P.13.3", "When:Event;Cost:Force(2);Step:BonusAttack(Primary);NEW:Step::BonusAttack.exclude(Defender);Cond:Attack(hit)", "Ev:AttackEnd", "w abilities.json (W0) ale wymaga P.13.3; tu fala W3"),
    "dbs32c": ("D", "P.13.2", "When:Phase;Cost:Token(Calculate);Step:GrantAction(Kinds(Coordinate));NEW:Cond::HasShipAbility(cel koordynacji)", "Phase(Engagement,Start)", "ograniczenie celu koordynacji: filtr celu w GrantAction (wątpliwe: moze wymagac haka)"),
    "dbs32c-siegeofcoruscant": ("D", "P.13.2", "When:Event;Cond:EvAction(Calculate);Cost:Charge;Step:GrantAction(Kinds(Jam))", "Ev:ActionPerformed", ""),
    "dbs404": ("D", "P.13.4", "Passive:AttackDice;Cond:Attack(range 1);When:Event;Mode:Must;Step:Damage(This,crit 1)", "Hook:AttackDice;Ev:AttackHit", ""),
    "dbs404-siegeofcoruscant": ("D", "P.13.4", "Passive:AttackDice;Cond:Attack(range 1);When:Event;Mode:Must;Step:Damage(This,crit 1)", "Hook:AttackDice;Ev:AttackHit", ""),
    "dengar": ("D", "P.13.3", "When:Event;Cond:InArc(This,EvOther,Front);Cost:Charge;Step:BonusAttack(target Attacker)", "Ev:Defended", ""),
    "dfs081": ("D", "P.13.3", "When:Window;Cond:Side(Defender,Friendly);Cond:Range(0-1);Cost:TokenOf(Defender,Calculate);Step:DiceChange(all Crit->Hit)", "Window:ModifyDefenseDice", ""),
    "dfs081-siegeofcoruscant": ("D", "P.13.3", "When:Window;Cost:Charge;Cost:Token(Calculate);Step:DiceCancel(Crit,1)", "Window:ModifyDefenseDice", ""),
    "dfs311": ("D", "P.13.1", "When:Phase;Target(friendly other 0-3);Step:Transfer(This->Target,Calculate)", "Phase(Engagement,Start)", ""),
    "dgs047": ("D", "P.13.2", "When:Event;Cond:InArc(This,Defender,Front);Step:Lock(Acquire);Step:If(InArc Bullseye,Gain(Defender,Strain))", "Ev:AttackEnd", ""),
    "dgs286": ("D", "P.13.1", "When:Window;Target(friendly other 0-1);Step:Transfer(Target->This,Calculate)", "Window:BeforeEngage", ""),
    "dis347": ("D", "P.13.2", "When:Phase;Target(any,1-3,cond LockedBy friendly);Step:Lock(Acquire);NEW:Cond::LockedBy", "Phase(Engagement,Start)", "\"object\" = takze przeszkody/urzadzenia (etap 13-14); statki od P.13.2"),
    "disl9b2-legendsandrelics": ("D", "P.13.4", "When:Phase;Mode:Must;Cond:Count(enemy Bullseye)>=1;Step:Lose(Charge);Passive:Initiative(1);Cond:Phase(Engagement);Cond:Counter(Charge,>=,1)", "Phase(Engagement,Start);Hook:Initiative", ""),
    "dist81": ("D", "P.13.3", "When:Window x2;Target(friendly,cond InArc(enemy,Each,Firing));Cost:TokenOf(Target,Calculate);Step:DiceChange(Focus->Evade|Hit)", "Window:ModifyAttackDice;Window:ModifyDefenseDice", ""),
    "dist81-siegeofcoruscant": ("D", "P.13.3", "When:Window x2;Step:DiceReroll(any);Step:Gain(Strain|Deplete,NEW:Num::Rerolled)", "Window:ModifyAttackDice;Window:ModifyDefenseDice", ""),
    "doctoraphra": ("D", "P.13.1", "When:Window;Cost:Token(Green,1);Cost:Charge;Target(any other 0-1,Not Stressed);Step:Gain(Target,Stress)", "Window:BeforeEngage", "cel po koszcie w tekscie; u nas cele przed kosztem (bez roznicy skutku)"),
    "dread": ("D", "P.13.1", "When:Event;Mode:Must;Cond:EvAction(Reload);Step:ForEach(Any arc Bullseye,Gain Deplete)", "Ev:ActionPerformed", "reload = akcja Reload (zalozenie)"),
    "drearenthal": ("D", "P.13.3", "When:Window;Cond:Side(Attacker,Friendly);NEW:Cond::Limited;Cond:InArc(This,Defender,Firing);Step:DiceReroll(1)", "Window:ModifyAttackDice", ""),
    "dt798": ("D", "P.13.3", "When:Window;Cond:Attack(Primary);Cond:Not(HasToken Strain);Step:Gain(Strain);Step:AttackDiceMod(1)", "Window:BeforeAttackRoll", "w abilities.json (W0) ale wymaga P.13.3; tu fala W3"),
    "durge": ("D", "P.13.3", "When:Window;Cond:Counter(Shield)<Num:Add(Rolled(Hit),Rolled(Crit));Step:DiceChange(Hit->Crit);Step:DiceCancel(Hit);NEW:Window::AfterNeutralize", "Window:AfterNeutralize", "\"active shield\" = Counter(Shield)"),
    "durge-separatistalliance": ("S", "P.13.5", "When:Event(przed zniszczeniem);Cost:Charge;Step:Special(odslon wszystkie, odrzuc Direct Hit i Pilot, napraw odkryte)", "zniszczenie (zastapienie)", "S: zastapienie zniszczenia i operacje na wielu kartach uszkodzen wg cechy"),
    "edonkappehl": ("D", "14d", "When:Event;Cond:Maneuver(blue|white,full);NEW:Cond::DeviceUsedThisRound;Step:Drop", "Ev:ManeuverExecuted", "zrzut urzadzenia: etap 14"),
    "elloasty": ("D", "P.13.4", "Passive:DialColor(Tallon red->white);NEW:Hook::DialColor.kind(tallon);Cond:HasToken(Stress,<=,2)", "Hook:DialColor", ""),
    "ember": ("D", "P.13.3", "When:Window;Mode:Must;Cond:Count(Damaged, SameSide z Defender, other, 0-1 od Defender)>=1;NEW:AttackFlag::NoSpendTokens(Focus,Calculate)", "Window:BeforeAttackRoll", ""),
    "emonazzameen": ("D", "14d", "Hook urzadzen etapu 14 (szablon zrzutu)", "Hook:DropTemplate(etap 14)", ""),
    "fearsomepredator": ("D", "P.13.2", "When:Setup;Mode:Must;Target(enemy);Step:Condition(Assign,fearfulprey)", "Setup", "P-D14 pkt 12"),
    "fennrau": ("D", "P.13.3", "When:Window x2;Cond:Attack(range 1);Step:AttackDiceMod(1)|DefenseDiceMod(1)", "Window:BeforeAttackRoll", "obrona: dodatkowa kosc obrony w oknie obroncy przed rzutem"),
    "finchdallow": ("D", "14d", "Hook urzadzen etapu 14 (bomba dotykajac statku)", "Hook:DropPlacement(etap 14)", ""),
    "finchdallow-evacuationofdqar": ("D", "14d", "Hook urzadzen etapu 14 (szablon zrzutu);Cost:Gain(Stress);Cond:Not(Stressed)", "Hook:DropTemplate(etap 14)", ""),
    "finn": ("D", "P.13.3", "When:Window x2;Step:Choose([DiceAdd(Blank)],[Gain Strain,DiceAdd(Focus)])", "Window:ModifyAttackDice;Window:ModifyDefenseDice", ""),
    "foremanproach": ("D", "P.13.1", "When:Window;Target(enemy,1-2,arc Bullseye);Step:Gain(This,Disarm);Step:Gain(Target,Tractor)", "Window:BeforeEngage", "zeton wiazki: skutek wiazki (ruch) z etapu 14 osobno"),
    "g4rgorvm": ("D", "P.13.2", "When:Event;Mode:Must;Step:ForEach(Any other 0-0,Damage crit 1)", "Ev:Defended", ""),
    "gamutkey": ("S", "P.13.5", "When:Phase;Cost:Charge(2);Target(This lub Turret, cond zetony okragle);Step:Special(zetony okragle nie znikaja w End Phase)", "Phase(End,Start)", "S: wylaczenie zdejmowania zetonow w End Phase dla jednego statku (zmiana zasady konca rundy)"),
    "generalgrievous": ("D", "P.13.3", "When:Window;Cond:Attack(Primary);Cond:Not(InArc(Defender,This,Firing));Step:DiceReroll(2)", "Window:ModifyAttackDice", ""),
    "genesisred": ("D", "P.13.2", "When:Event;Mode:Must;Step:Remove(This,Focus+Evade all);Step:Gain(Focus,Num:Tokens(EvOther,Focus));Step:Gain(Evade,Num:Tokens(EvOther,Evade))", "Ev:LockAcquired", ""),
    "geonosianprototype": ("D", "P.13.3", "When:Window;Cond:Attack(weapon Missile|Cannon);Cost:TokenOf(Defender,Tractor);Step:DiceReroll(2)", "Window:ModifyAttackDice", ""),
    "gideonhask-xiclasslightshuttle": ("D", "P.13.3", "When:Window;Cond:Side(Attacker,Friendly);Cond:Size(small);Cond:Range(0-2);Cond:Damaged(Defender);NEW:Num::DiceRolled;NEW:Step::RollExtraDie;Step:Gain(Attacker,Strain)", "Window:ModifyAttackDice", "\"rolled 2 or fewer\" = po rzucie, wiec dokladanie kosci po rzucie (nie AttackDiceMod)"),
    "gorgol": ("D", "P.13.2", "When:Phase;Step:Gain(This,Disarm);Target(friendly 1-2);Step:Gain(Target,Tractor);Step:Repair(Target,faceup Ship trait)", "Phase(System,During)", ""),
    "graz": ("D", "P.13.4", "Passive:AttackDice;Passive:DefenseDice;Cond:InArc(enemy,This,FullRear)", "Hook:AttackDice;Hook:DefenseDice", "\"behind\" przyjete jako pelny tylny luk przeciwnika (do sprawdzenia w RR)"),
    "greersonnel": ("D", "14", "When:Event;Cond:Maneuver(full);Step:Rotate(arc Turret)", "Ev:ManeuverExecuted", "obrot wiezyczki poza akcja: krok obrotu etapu 14"),
    "grudge": ("D", "14d", "When:Window(rzut urzadzenia);Subject:urzadzenie przyjazne 0-2;Step:DiceReroll(1)", "Ev:Detonated", ""),
    "guildbountyhunter": ("D", "P.13.3", "When:Window;Cond:Attack(range 1-2);Cost:ChargeOf(Illicit non-recurring);Step:DiceChange(Focus->Crit)", "Window:ModifyAttackDice", ""),
    "guri": ("D", "P.13.1", "When:Phase;Cond:Count(enemy 0-1)>=1;Step:Gain(Focus)", "Phase(Engagement,Start)", ""),
    "hansolo": ("D", "P.13.3", "When:Window x2;Cond:Attack(obstructed,Primary);Step:AttackDiceMod(1)|DefenseDiceMod(1)", "Window:BeforeAttackRoll", "obstructed: zalozenie jak blackout"),
    "hansolo-scavengedyt1300": ("D", "13", "Passive:hak rozstawienia (poza zasiegiem 3 wrogow)", "Hook:SetupPlacement(etap 13)", "rozstawienie: etap 13"),
    "haorchallprototype": ("D", "P.13.3", "When:Event;Subject:Enemy(0-2,arc Bullseye);Cond:Side(Defender,Friendly);Cond:Not(Is(Defender,This));Step:GrantAction(Kinds(Calculate,Lock))", "Ev:AttackDeclared", ""),
    "haorchallprototype-siegeofcoruscant": ("D", "P.13.3", "When:Event;Subject:Enemy(arc Bullseye);Cond:Side(Defender,Friendly);Cond:Not(Is(Defender,This));Step:GrantAction(Kinds(Calculate,Lock))", "Ev:AttackDeclared", "scenario feature pominiete (brak scenariuszy)"),
    "holo": ("D", "P.13.1", "When:Phase;Mode:Must;Target(friendly other 0-2);Step:Transfer(This->Target,dowolny zeton wybrany)", "Phase(Engagement,Start)", "Must z wyborem = obowiazek; bez zetonow pominiete"),
    "hondoohnaka": ("D", "P.13.2", "When:Action;Target x2(Any 0-3,non-huge,TWOTGT);Step:GrantAction(OnBarOf This,even_stressed)x2;Step:Gain(Calculate)", "Action", "P-D14 pkt 12"),
    "ig101": ("D", "P.13.2", "When:Phase;Step:Repair(This,faceup)", "Phase(System,Start)", "\"At the start of the System Phase\": moment Start fazy System (zalozenie P-D14 nr 52: System bez kolejki)"),
    "ig102": ("D", "P.13.3", "When:Window;Cond:Initiative(Attacker,>=,Num:Initiative(P.13.0)(This));Step:DiceChange(Blank->Focus)", "Window:ModifyDefenseDice", ""),
    "ig111": ("D", "P.13.3", "When:Event;Cond:Attack(missed);Target(enemy arc Bullseye);Step:Gain(This,Deplete);Step:Damage(Target,hit 1)", "Ev:AttackMissed", ""),
    "ig88a": ("D", "P.13.1", "When:Phase;Target(friendly 1-3,HasAction Calculate);Step:Transfer(This->Target,Calculate)", "Phase(Engagement,Start)", ""),
    "ig88b": ("D", "P.13.3", "When:Event;Step:BonusAttack(Slot Cannon)", "Ev:AttackMissed", ""),
    "ig88c": ("D", "14", "When:Event;Cond:EvAction(Boost);Step:GrantAction(Kinds(Evade))", "Ev:ActionPerformed", "ActionKind nie ma Boost/BarrelRoll (akcje ruchu): moment po takiej akcji z etapu 14"),
    "ig88d": ("N", "", "", "", "N: zamiana szablonu manewru obsluzona przez maneuver_options (abilities.json), poza silnikiem v2; wpis None w W0"),
    "inaldra": ("D", "P.13.3", "When:Window x2;Step:Damage(This,hit 1);Step:DiceReroll(any)", "Window:ModifyAttackDice;Window:ModifyDefenseDice", "obrazenia z karty w ataku ida po ataku (ograniczenie P.13.2)"),
    "jangofett": ("D", "P.13.3", "When:Window x2;Cond:Attack(Primary dla ataku);NEW:Cond::RevealedManeuver(porownanie trudnosci dwoch statkow);Step:DiceChange(enemy Focus->Blank)", "Window:ModifyAttackDice;Window:ModifyDefenseDice", ""),
    "jarekyeager": ("D", "P.13.4", "Passive;NEW:Hook::RedManeuverWhileStressed;Cond:HasToken(Stress,<=,2);Cond:Damaged|CritDamaged", "Hook:RedManeuverWhileStressed", ""),
    "jaycristubbs": ("D", "P.13.1", "When:Event;Cond:Maneuver(blue,full);Target(friendly 0-1);Step:Remove(Target,Stress)", "Ev:ManeuverExecuted", ""),
    "jessikapava": ("D", "P.13.3", "When:Window x2;Step:Choose([Cost Charge],[Cost ChargeOf(Astromech non-recurring)]);Step:DiceReroll(Count friendly other 0-1);Step:DiceReroll(max Num)", "Window:ModifyAttackDice;Window:ModifyDefenseDice", ""),
    "jophseastriker": ("D", "P.13.1", "When:Event;Mode:Must;NEW:Ev::ShieldLost;Step:Gain(Evade)", "Ev:ShieldLost", ""),
    "joyrekkoff": ("D", "P.13.3", "When:Window;Cost:ChargeOf(Torpedo);Step:DefenseDiceMod(-1)", "Window:BeforeAttackRoll", ""),
    "juljerjerrod": ("D", "14", "When:Event;Cond:EvAction(Boost);Cost:Charge;Step:Remove(non-lock red/orange)", "Ev:ActionPerformed", "ActionKind nie ma Boost/BarrelRoll (akcje ruchu): moment po takiej akcji z etapu 14"),
    "kaatoleeachos": ("D", "P.13.1", "When:Phase;Target(friendly 0-2);Step:Transfer(Target->This,Focus|Evade)", "Phase(Engagement,Start)", ""),
    "kadsolus": ("D", "P.13.1", "When:Event;Mode:Must;Cond:Maneuver(red,full);Step:Gain(Focus,2)", "Ev:ManeuverExecuted", ""),
    "kananjarrus-hwk290lightfreighter": ("D", "P.13.3", "When:Window;Cond:Any(Is(Defender,This),InArc(This,Defender,Turret));Cond:Side(Defender,Friendly);Cost:Force;Step:AttackDiceMod(-1)", "Window:BeforeAttackRoll", ""),
    "karekun": ("D", "14", "Hook ruchu etapu 14 (szablon boost 1 turn)", "Hook:BoostTemplate(etap 14)", ""),
    "kathscarlet": ("D", "P.13.4", "Passive:AttackDice;Cond:Attack(Primary);Cond:Count(friendly,0-0 od Defender,NEW:Cond::Limited=nie)>=1", "Hook:AttackDice", ""),
    "kavil": ("D", "P.13.4", "Passive:AttackDice;NEW:Cond::Attack.arc(nie Front)", "Hook:AttackDice", ""),
    "kazudaxiono": ("D", "P.13.3", "When:Window x2;Cond:Attack(Primary);Num:Initiative(P.13.0);NEW:Num::DamageCards;Step:AttackDiceMod(1)|DefenseDiceMod(1)", "Window:BeforeAttackRoll", ""),
    "kazudaxiono-legendsandrelics": ("D", "P.13.3", "When:Window x2;NEW:Num::DamageCards;Step:DiceChange(Focus->Evade|Hit)", "Window:ModifyAttackDice;Window:ModifyDefenseDice", ""),
    "kelrodoaiholdout": ("D", "P.13.2", "When:Event(This);Target(friendly,NEW:Cond::ShipType/Name Kelrodo-Ai,0-3);Step:Transfer(Green all);NEW:Step::Lock.TransferHolder", "Ev:ShipDestroyed", "przeniesienie posiadacza namierzen (MoveAll przenosi cel, nie posiadacza)"),
    "ketsuonyo": ("D", "P.13.1", "When:Phase;Target(any 0-1,arc Front i Turret);Step:Gain(Target,Tractor)", "Phase(Engagement,Start)", "dwa luki naraz: ArcSel AnyOf/AllOf (zalozenie AllOf)"),
    "koshkafrost": ("D", "P.13.3", "When:Window x2;Cond:Stressed(enemy);Step:DiceReroll(1)", "Window:ModifyAttackDice;Window:ModifyDefenseDice", ""),
    "krassistrelix": ("D", "P.13.4", "Passive;NEW:Hook::WeaponArc(Front->Rear dla specjalnych);When:Window;Cond:Attack(weapon special);Step:DiceReroll(1)", "Hook:WeaponArc;Window:ModifyAttackDice", ""),
    "kyloren": ("D", "P.13.2", "When:Event;Cost:Force;Step:Condition(Assign,illshowyouthedarkside,EvOther)", "Ev:Defended", ""),
    "kyloren-evacuationofdqar": ("S", "P.13.5", "When:Event(przed DamageCardDealt);Subject:Enemy(arc Bullseye);Cost:Force;Step:Special(karta odkryta zamiast zakrytej)", "Ev:DamageCardDealt(przed)", "S: zastapienie sposobu przydzielenia karty uszkodzen (ReplaceEvent tylko dla TokenGained)"),
    "l337": ("D", "P.13.4", "Passive:DialColor(bank -1 trudnosci);Cond:Counter(Shield,=,0)", "Hook:DialColor", ""),
    "laetinashera": ("D", "P.13.3", "When:Event x2;Mode:Must;Cond:Attack(missed);Step:Gain(Evade)", "Ev:AttackEnd;Ev:Defended", ""),
    "landocalrissian": ("D", "P.13.3", "When:Window x2;Cond:Not(Stressed);Step:Gain(Stress);Step:DiceReroll(all Blank);NEW:Step::DiceReroll.face", "Window:ModifyAttackDice;Window:ModifyDefenseDice", "\"after you roll dice\" takze poza atakiem (rzuty z kart) - pominiete"),
    "landocalrissian-scavengedyt1300": ("D", "P.13.2", "When:Event x2;Cond:Maneuver(red,full);Cond:EvAction(red);Target(friendly 0-2,count 1-16);Step:Lose(This,Charge,NEW:Num::TargetCount);Step:ForEach(Targets,GrantAction(Any,even_stressed))", "Ev:ManeuverExecuted;Ev:ActionPerformed", "koszt zalezny od liczby celow: CanPay przed wyborem nie zadziala wprost"),
    "lapin": ("D", "P.13.3", "When:Window x2;Mode:Must;Cond:Stressed(enemy);Step:AttackFlag(NoDefenseMods|NoAttackMods)", "Window:BeforeAttackRoll", "AttackFlag::NoAttackMods obok NoDefenseMods (lista flag otwarta)"),
    "lattsrazzi": ("D", "P.13.2", "When:Phase;Target(any 1-1);Cost:LockOn(Target);Step:Gain(Target,Tractor)", "Phase(Engagement,Start)", ""),
    "leemakai": ("D", "P.13.2", "When:Window;Cond:Count(enemy,cond InArc(Each,This,Front))=0;Target(enemy,arc FullFront);Step:Lock(Acquire)", "Window:BeforeEngage", ""),
    "legafossang": ("D", "14d", "When:Window;Cond:Attack(Primary|Turret);Step:DiceReroll(Count urzadzen i friendly calculating w luku ataku);Step:DiceReroll(max Num);NEW:ArcSel::AttackArc;NEW:Cond::DeviceInArc", "Window:ModifyAttackDice", "liczenie urzadzen: etap 14"),
    "lieutenantbastian": ("D", "P.13.2", "When:Event;Subject:Any(1-2);Step:Lock(Acquire on Ev)", "Ev:DamageCardDealt", ""),
    "lieutenantdormitz": ("D", "13", "Passive:hak rozstawienia (inne male statki w zasiegu 0-2)", "Hook:SetupPlacement(etap 13)", ""),
    "lieutenantgalek": ("S", "P.13.5", "When:Event;Subject:Friendly(other 0-2);Step:GrantAction(Kinds(Coordinate),even_stressed);Step:Special(koordynowany tylko akcje z paska Galeka)", "Ev:ShipDestroyed", "S: ograniczenie akcji koordynowanego statku do paska Galeka (zmiana przebiegu koordynacji, jak maul)"),
    "lieutenantlehuse": ("D", "P.13.3", "When:Window;NEW:Cost::LockOf(friendly other,Defender);Step:DiceReroll(any)", "Window:ModifyAttackDice", ""),
    "lieutenantlehuse-evacuationofdqar": ("D", "P.13.2", "When:Phase;Target(any 1-3,NEW:Cond::LockedBy friendly);Step:Lock(Acquire);Step:Lock(Break friendly on Target)", "Phase(Engagement,Start)", "\"object\" jak dis347"),
    "lieutenantrivas": ("D", "P.13.2", "When:Event;Subject:Any(1-2);Cond:EvToken(red|orange);Cond:Not(CanPay(LockOn(Ev)));Step:Lock(Acquire on Ev)", "Ev:TokenGained", ""),
    "lieutenanttavson": ("D", "P.13.2", "When:Event;Cost:Charge;Step:GrantAction(Any)", "Ev:DamageSuffered", ""),
    "lingaava": ("D", "P.13.2", "When:Setup;Step:Condition(Assign,primedforspeed,This);Target(friendly other,count 0-2,NEW:Cond::ShipType(TIE/fo|TIE/sf),NEW:Cond::HasUpgradeSlot(Modification)=0);Step:ForEach(Targets,Condition)", "Setup", ""),
    "longshot": ("D", "P.13.4", "Passive:AttackDice;Cond:Attack(Primary,range 3)", "Hook:AttackDice", ""),
    "lulolampar": ("D", "P.13.4", "Passive:AttackDice(+1);Passive:DefenseDice(-1);Cond:Stressed;Cond:Attack(Primary)", "Hook:AttackDice;Hook:DefenseDice", ""),
    "magnaguardprotector": ("D", "P.13.2", "When:Setup;Mode:Must;Target(friendly other);Step:Condition(Assign,guarded)", "Setup", ""),
    "majorstridan": ("S", "P.13.5", "Passive;Step:Special(pomiar zasiegu przy koordynacji i ulepszeniach)", "Hook:CoordinateRange;zasieg ulepszen", "S: zmienia pomiar zasiegu dla koordynacji i wszystkich wlasnych ulepszen (nie jeden hak)"),
    "majorvonreg": ("D", "P.13.1", "When:Phase;Target(enemy arc Bullseye);Step:Choose([Gain Deplete],[Gain Strain])", "Phase(System,During)", "P-D14 pkt 12"),
    "manaroo": ("D", "P.13.1", "When:Phase;Target(friendly 0-1);Step:Transfer(This->Target,all Green)", "Phase(Engagement,Start)", ""),
    "mandalorianroyalguard": ("D", "P.13.3", "When:Window;Cond:Side(Defender,Friendly);Cond:Not(Size small);NEW:ArcSel::AttackArc(This w luku ataku);Step:Gain(Deplete);Step:Gain(Strain);Step:DiceChange(any->Evade)", "Window:ModifyDefenseDice", ""),
    "maul": ("S", "P.13.5", "When:Event(trwajaca koordynacja);Cost:Force;Step:Special", "Ev:ActionPerformed(Coordinate)", "S: zmiana koloru i zakresu trwajacej akcji koordynacji (P-D14 pkt 12)"),
    "merlcobben": ("D", "P.13.3", "When:Window;Mode:Must;Cond:Side(Attacker,Friendly);Cond:Range(This,Attacker,0,2);Cond:Attack(Primary);Cond:InArc(Defender,This,Bullseye);Step:DefenseDiceMod(-1)", "Window:BeforeAttackRoll", "obowiazkowa zmiana kosci cudzego ataku jako Must w oknie (nie Passive, bo haki licza tylko karty statku)"),
    "midnight": ("D", "P.13.3", "When:Window x2;Mode:Must;Cond:CanPay(LockOn(enemy));Step:AttackFlag(NoDefenseMods|NoAttackMods)", "Window:BeforeAttackRoll", ""),
    "moraloeval": ("S", "14", "Step:Special(ucieczka -> rezerwa, powrot przy krawedzi)", "ucieczka statku (etap 14)", "S: zastapienie ucieczki z planszy, rezerwa i ponowne ustawienie (geometria)"),
    "muse": ("D", "P.13.1", "When:Phase;Target(friendly 0-1);Step:Remove(Target,Stress)", "Phase(Engagement,Start)", ""),
    "nashtahpup": ("S", "14", "Step:Special(dokowanie, rozmieszczenie awaryjne, przejecie nazwy/inicjatywy/zdolnosci Hound's Tooth)", "dokowanie (etap 14)", "S: dokowanie i dziedziczenie zdolnosci zniszczonego statku"),
    "ndrusuhlak": ("D", "P.13.4", "Passive:AttackDice;Cond:Attack(Primary);Cond:Count(friendly other 0-2)=0", "Hook:AttackDice", ""),
    "niennunb": ("D", "P.13.1", "When:Event;Cond:EvToken(Stress);Cond:Count(enemy 0-1 arc Front)>=1;Step:Remove(This,Stress)", "Ev:TokenGained", "w abilities.json: fala W0"),
    "nightfall": ("D", "14", "When:Event x2;Mode:Must;NEW:Cond::MovedThrough;Cond:EvAction(Boost);Step:ForEach(statki przelecone,Gain Jam 2)", "Ev:ManeuverExecuted;Ev:ActionPerformed", "zbior statkow przeleconych: NEW ShipSet z toru ruchu"),
    "nimichireen": ("D", "P.13.3", "When:Window;Cond:Initiative(Defender,>,Num:Initiative(P.13.0)(This));Step:DiceChange(Blank->Focus)", "Window:ModifyAttackDice", ""),
    "nodinchavdri": ("D", "P.13.2", "When:Event x2;Cond:EvAction(Coordinate);Cond:HasToken(Stress,<=,2);Step:GrantAction(OnBarOf This,color Red,even_stressed)", "Ev:ActionPerformed;Ev:Coordinated", ""),
    "nomlumb": ("D", "14", "When:Event;Mode:Must;Cond:Not(InArc(This,Attacker,Turret));Step:Rotate(arc Turret do luku z atakujacym)", "Ev:AttackDeclared", "obrot wiezyczki: krok etapu 14"),
    "nomlumb-rogueclassstarfighter": ("S", "P.13.5", "When:Phase;Target(enemy arc Front);Step:Special(inicjatywa rowna inicjatywie celu do konca rundy)", "Phase(Engagement,Start);Hook:Initiative", "S: Timed z wartoscia liczona z innego statku (Timed.value to stala)"),
    "null": ("D", "P.13.4", "Passive:Initiative(7);Cond:Not(Damaged)", "Hook:Initiative", ""),
    "oldteroch": ("D", "P.13.1", "When:Phase;Target(enemy 1-1);Cond:InArc(Target,This,Front);Step:Remove(Target,all Green)", "Phase(Engagement,Start)", "P-D14 pkt 12"),
    "omega2-evacuationofdqar": ("D", "P.13.4", "Passive:LockRange;NEW:Passive.aura(inne przyjazne statki);NEW:Cond::ShipType(TIE)", "Hook:LockRange", "\"objects\" = takze przeszkody (etap 13)"),
    "onderonoppressor": ("D", "14", "When:Event x2;Mode:Must;Cond:EvAction(BarrelRoll);NEW:Cond::Maneuver.kind(sideslip);Cond:Stressed;Step:Gain(Calculate)", "Ev:ActionPerformed;Ev:ManeuverExecuted", "ActionKind nie ma Boost/BarrelRoll (akcje ruchu): moment po takiej akcji z etapu 14"),
    "outerrimpioneer": ("D", "13", "Passive;NEW:Passive.aura(przyjazne 0-1);Hook przeszkod etapu 13 (atak w zasiegu 0 przeszkody)", "Hook:AttackAtObstacle(etap 13)", ""),
    "overseeryushyn": ("D", "P.13.2", "When:Event;Subject:Friendly(1-1);Cond:EvToken(Disarm);Cond:Not(Stressed(Ev));Cost:Charge;Step:ReplaceEvent;Step:Gain(Ev,Stress)", "Ev:TokenGained", ""),
    "padric": ("D", "14d", "When:Event;NEW:Cond::LockedBy(This,urzadzenie);Step:ForEach(enemy 0-1 od urzadzenia,Gain Strain)", "Ev:Detonated", ""),
    "paigetico": ("D", "14d", "When:Event;Cost:Charge;Step:Drop", "Ev:DeviceDropped", ""),
    "palobgodalhi": ("D", "P.13.1", "When:Phase;Target(enemy 0-2,arc Firing);Step:Transfer(Target->This,Focus|Evade)", "Phase(Engagement,Start)", ""),
    "pammichnerrogoode": ("D", "P.13.4", "Passive;NEW:Hook::RedManeuverWhileStressed;Cond:HasToken(Stress,<=,2)", "Hook:RedManeuverWhileStressed", ""),
    "pettyofficerthanisson": ("D", "P.13.1", "When:Event;Subject:Any(0-2,arc Front);Cond:Phase(Activation|Engagement);Cond:EvToken(Stress);Cost:Charge;Step:Gain(Ev,Tractor)", "Ev:TokenGained", ""),
    "pettyofficerthanisson-evacuationofdqar": ("D", "P.13.1", "When:Event;Subject:Any(0-2,arc Front);Cond:Phase(Activation|Engagement);Cond:EvToken(Deplete|Strain);Cost:Charge;Step:Gain(Ev,Stress)", "Ev:TokenGained", ""),
    "phlacarphoccprototype": ("S", "P.13.5", "When:Phase;Cost:LockOn(Target);Step:Special(podglad tarczy manewrow)", "Phase(System,During)", "S: informacja ukryta (tarcza zakryta, commit/ujawnienie jak fair.rs)"),
    "phlacarphoccprototype-siegeofcoruscant": ("D", "P.13.1", "When:Phase;Mode:Must;Cond:Count(enemy arc Bullseye)>=1;Step:Gain(Calculate)", "Phase(Engagement,Start)", ""),
    "poedameron": ("D", "P.13.2", "When:Event;Cost:Charge;Step:GrantAction(white,color Red);NEW:GrantAction.filter::White", "Ev:ActionPerformed", ""),
    "poedameron-evacuationofdqar": ("D", "P.13.2", "When:Event;Cost:Charge;Step:GrantAction(white,color Red);NEW:GrantAction.filter::White", "Ev:ActionPerformed", "tekst jak poedameron (spacja w 1[Charge]), bez same_as"),
    "poedameron-scavengedyt1300": ("D", "14", "When:Window(przed manewrem);Cost:Charge;Step:Timed(hak ignorowania przeszkod);When:Event;Cost:Charge(2);Step:Choose([GrantAction Boost white],[GrantAction BarrelRoll red, potem Expose 1])", "Window:BeforeManeuver?;Ev:ManeuverExecuted;Hook:IgnoreObstacles(etap 13)", "boost/beczka z karty: etap 14; \"before you execute\" = okno po odslonieciu tarczy (DialRevealed)"),
    "poedameron-swz68": ("D", "P.13.2", "When:Event;Subject:Friendly(0-2);Cond:Phase(Activation);Cost:Charge(2);Step:GrantAction(Ev,white,color Red);NEW:GrantAction.filter::White", "Ev:ActionPerformed", "\"during its activation\": warunek, ze Ev jest aktywowanym statkiem"),
    "precisehunter": ("D", "P.13.3", "When:Window;Cond:InArc(This,Defender,Bullseye);Step:DiceReroll(Blank,1);NEW:Step::DiceReroll.face", "Window:ModifyAttackDice", ""),
    "previzsla": ("D", "P.13.3", "When:Window;Cond:Initiative(Defender,>=,Num:Initiative(P.13.0)(This));Cost:Charge(2);Step:AttackDiceMod(1)", "Window:BeforeAttackRoll", ""),
    "princexizor": ("D", "P.13.3", "When:Window;Target(friendly other 0-1,NEW:ArcSel::AttackArc);Step:Damage(Target,hit|crit);Step:DiceCancel(matching);NEW:Window::AfterNeutralize", "Window:AfterNeutralize", ""),
    "princexizor-armedanddangerous": ("D", "P.13.3", "When:Event;Cond:HasToken(Defender,Strain,>=,1);Step:Remove(This,Stress)", "Ev:AttackDeclared", ""),
    "q90": ("D", "14", "When:Event;Cond:Maneuver(full);NEW:Cond::Maneuver.kind(advanced);Step:GrantAction(Kinds(Calculate,BarrelRoll),even_stressed);Step:Gain(Strain)", "Ev:ManeuverExecuted", "\"advanced\" = zbior kierunkow w Cond::Maneuver; beczka z karty: etap 14"),
    "quickdraw": ("D", "P.13.3", "When:Event;NEW:Ev::ShieldLost;Cost:Charge;Step:BonusAttack(Primary)", "Ev:ShieldLost", ""),
    "quinnjast": ("D", "P.13.1", "When:Phase;Step:Gain(Disarm);Step:ChooseCard(wlasne ulepszenie z ladunkiem < max);Step:Recover(ChargeOf(Chosen))", "Phase(Engagement,Start)", "P-D14 pkt 12"),
    "r1j5": ("S", "P.13.5", "When:Event(przed Expose);Step:Special(podglad zakrytych kart uszkodzen i wybor)", "Expose(przed)", "S: informacja ukryta (zakryte karty uszkodzen) i zastapienie odsloniecia"),
    "recoil": ("D", "P.13.4", "Passive;NEW:Hook::TreatAsBullseye(Front 0-1);Cond:Stressed", "Hook:TreatAsBullseye", ""),
    "rey": ("D", "P.13.3", "When:Window x2;Cond:InArc(This,enemy,Front);Cost:Force;Step:DiceChange(Blank->Evade|Hit)", "Window:ModifyAttackDice;Window:ModifyDefenseDice", ""),
    "ronithblario": ("D", "P.13.3", "When:Window x2;Target(friendly other,cond InArc(Each,enemy,Turret));Cost:TokenOf(Target,Focus);Step:DiceChange(Focus->Evade|Hit)", "Window:ModifyAttackDice;Window:ModifyDefenseDice", ""),
    "rookkast": ("D", "P.13.3", "When:Window;Step:Gain(Strain);When:Window;Cond:Attack(Primary);Cond:HasToken(Strain);Step:DiceChange(Blank|Focus->Hit)", "Window:BeforeEngage;Window:ModifyAttackDice", ""),
    "rosetico": ("D", "P.13.3", "When:Window x2;Step:DiceReroll(Count friendly other w luku ataku);Step:DiceReroll(max Num);NEW:ArcSel::AttackArc", "Window:ModifyAttackDice;Window:ModifyDefenseDice", ""),
    "rush": ("D", "P.13.4", "Passive:Initiative(6);Cond:Damaged", "Hook:Initiative", ""),
    "sabinewren-lancerclasspursuitcraft": ("D", "P.13.3", "When:Window;Cond:InArc(This,Attacker,Turret);Cond:Range(0-2);Step:DiceAdd(Focus)", "Window:ModifyDefenseDice", ""),
    "sarcoplank": ("S", "P.13.5", "Passive:DefenseDice;Step:Special(zwinnosc = predkosc wykonanego manewru)", "Hook:DefenseDice", "S: wartosc haka liczona z predkosci manewru tej rundy (Passive.value to stala)"),
    "scorch": ("D", "P.13.3", "When:Window;Cond:Attack(Primary);Cond:Not(Stressed);Step:Gain(Stress);Step:AttackDiceMod(1)", "Window:BeforeAttackRoll", "w abilities.json (W0) ale wymaga P.13.3; tu fala W3"),
    "scorch-tiesebomber": ("D", "P.13.3", "When:Window;Cond:Side(Attacker,Friendly);Cond:Range(0-1);Cond:Attack(Primary);Cost:DieResult(Hit,1);Step:Later(AttackEnd,Gain(Defender,Strain))", "Window:ModifyAttackDice", "koszt placi atakujacy (wlasciciel ten sam)"),
    "seftinvanik": ("D", "14", "When:Event;Cond:EvAction(Boost);Target(friendly 1-1);Step:Transfer(This->Target,Evade)", "Ev:ActionPerformed", "ActionKind nie ma Boost/BarrelRoll (akcje ruchu): moment po takiej akcji z etapu 14"),
    "serissu": ("D", "P.13.3", "When:Window;Cond:Side(Defender,Friendly);Cond:Range(0-1);Step:DiceReroll(1)", "Window:ModifyDefenseDice", ""),
    "shasazaro": ("D", "P.13.1", "When:Event;Target(friendly 0-2,arc FullRear);Step:ChooseToken(wlasny zielony);Step:Gain(Target,NEW:Token::Chosen)", "Ev:Defended", "zeton jest kopiowany, nie przenoszony"),
    "solsixxa": ("D", "14d", "Hook urzadzen etapu 14 (szablon zrzutu)", "Hook:DropTemplate(etap 14)", ""),
    "static": ("D", "P.13.3", "When:Window;Cond:Attack(Primary);Cost:LockOn(Defender);Cost:Token(Focus);Step:DiceChange(all->Crit)", "Window:ModifyAttackDice", ""),
    "stomeronistarck-evacuationofdqar": ("S", "P.13.5", "Step:Special(zamiana tarczy manewrow statku przy imporcie)", "import eskadry", "S: zamiana tarczy manewrow T-70 na RZ-2 (dane statku przy imporcie, nie silnik zdolnosci)"),
    "sunfac": ("D", "P.13.4", "Passive:AttackDice;Cond:Attack(Primary);Cond:HasToken(Defender,Tractor)", "Hook:AttackDice", ""),
    "sunnybounder": ("D", "P.13.3", "When:Window x2;NEW:Cond::AllDiceSame;Step:DiceAdd(matching)", "Window:ModifyAttackDice;Window:ModifyDefenseDice", "\"after you roll or reroll\": klik w oknie modyfikacji po przerzucie"),
    "suralindajavos": ("D", "14", "When:Event;Cond:Maneuver(partial);Step:Gain(Strain);Step:Rotate(90|180)", "Ev:ManeuverExecuted", "czesciowe wykonanie (najechanie) etap 13, obrot etap 14"),
    "takajamoreesa": ("D", "P.13.2", "When:Event;Mode:Must;Target(any 0-1 from Ev,Not Is Ev);Step:Gain(Target,Jam)", "Ev:Jammed", "P-D14 pkt 12"),
    "tallissanlintra": ("D", "P.13.3", "When:Window;Cond:Side(Attacker,Enemy);Cond:InArc(This,Attacker,Bullseye);Cost:Charge;Step:DefenseDiceMod(1)", "Window:BeforeAttackRoll", ""),
    "tallissanlintra-evacuationofdqar": ("D", "P.13.3", "When:Window;Cond:Side(Attacker,Enemy);Cond:InArc(This,Attacker,Bullseye);Cost:Charge;Step:DefenseDiceMod(1)", "Window:BeforeAttackRoll", "tekst prawie jak tallissanlintra, bez same_as"),
    "talonbanecobra": ("D", "P.13.4", "Passive:AttackDice;Passive:DefenseDice;Cond:Attack(range 3 obrona / range 1 atak)", "Hook:AttackDice;Hook:DefenseDice", ""),
    "tamararyvora-legendsandrelics": ("D", "P.13.3", "When:Window;Cond:CanPay(LockOn(Attacker));Step:DiceReroll(1,kosc wybiera Tamara)", "Window:ModifyAttackDice", "przerzut cudzych kosci wskazanych przez wlasciciela karty (okno obroncy na kosciach ataku)"),
    "tapusk": ("S", "P.13.5", "When:Phase;Cost:Charge(2);Step:Special(blokada odzyskania ladunku/Mocy wrogiego statku)", "Phase(End)", "S: zastapienie odzyskania ladunku/Mocy w End Phase (zdarzenie odzyskania nie istnieje)"),
    "teltrevura": ("S", "14", "Step:Special(zastapienie zniszczenia, rezerwa, powrot przy krawedzi)", "zniszczenie (zastapienie)", "S: zastapienie zniszczenia, odrzucenie kart, rezerwa i ponowne ustawienie"),
    "temminwexley": ("D", "14", "When:Event;Cond:Maneuver(speed 2-4,full);Step:GrantAction(Kinds(Boost))", "Ev:ManeuverExecuted", "boost z karty: etap 14"),
    "temminwexley-swz68": ("D", "P.13.2", "When:Phase;Step:ForEach(friendly 0-3,NEW:Cond::ShipType(T-70),May(Gain Strain,Flip(Configuration),Gain Calculate))", "Phase(Engagement,Start)", "Flip karty innego statku: CardSel ze ShipRef (zalozenie)"),
    "tezanasz": ("D", "P.13.3", "When:Window;Cond:Side(Attacker,Friendly);Cond:Range(0-2);Cond:Count(friendly to attacker w Left Defendera)>=1 i Right;Step:DiceReroll(1)", "Window:ModifyAttackDice", ""),
    "theironassembler": ("D", "13", "When:Event;Subject:Friendly(0-1);NEW:Ev::ManeuverSkipped;Cost:Charge;Cond:przeszkoda asteroida/debris w zasiegu 0;Step:May(Repair)", "Ev:ManeuverSkipped", "przeszkody: etap 13"),
    "themandalorian": ("D", "P.13.3", "When:Window x2;Cond:Count(enemy,cond All(InArc(Each,This,Front),Range(Each,This,1,2)))>=2;Step:DiceChange(Blank->Focus)", "Window:ModifyAttackDice;Window:ModifyDefenseDice", ""),
    "theta3-evacuationofdqar": ("D", "P.13.1", "When:Phase;Cond:HasToken(Green,=,0);Cost:Charge;Step:Gain(Evade)", "Phase(Engagement,Start)", ""),
    "theta4-evacuationofdqar": ("D", "P.13.3", "When:Window;Cond:InArc(This,Attacker,Turret);Cost:Charge;Cost:ChargeOf(Missile);Step:DiceReroll(2,kosci wybiera Theta)", "Window:ModifyAttackDice", ""),
    "thweek-legendsandrelics": ("D", "P.13.1", "When:Phase;Step:Gain(Tractor);When:Phase;Step:Gain(Deplete);Step:Remove(Tractor)", "Phase(System,During);Phase(Engagement,Start)", ""),
    "tn3465": ("D", "P.13.3", "When:Window;Cond:Side(Attacker,Friendly);Cond:Not(Is(Attacker,This));Cond:Range(This,Defender,0,1);Step:Damage(This,crit 1);Step:DiceChange(any->Crit)", "Window:ModifyAttackDice", ""),
    "toranikulda": ("D", "P.13.2", "When:Event;Mode:Must;Step:ForEach(enemy arc Bullseye,ChooseBy(Each,[Cost Token Green],[Damage hit 1]))", "Ev:AttackEnd", "P-D14 pkt 12"),
    "torkilmux": ("D", "P.13.4", "When:Phase;Target(any arc Firing);Step:Timed(EngageInitiative,0,Target,EndOfRound)", "Phase(Engagement,Start);Hook:EngageInitiative", ""),
    "torphun": ("D", "P.13.3", "When:Event;Cond:Destroyed(Defender);Step:GrantAction(Any,even_stressed);Step:May(Gain Strain 2,BonusAttack)", "Ev:AttackEnd", ""),
    "unkarplutt": ("D", "P.13.1", "When:Phase;Mode:Must;Cond:Count(any other 0-0)>=1;Step:Gain(This,Tractor);Step:ForEach(any other 0-0,Gain Tractor)", "Phase(Engagement,Start)", ""),
    "venisadoza": ("D", "P.13.4", "Passive;NEW:Hook::WeaponArc(Front->Rear, zasieg 1-2 dla Torpedo/Missile)", "Hook:WeaponArc", "May: wybor przy deklaracji ataku"),
    "vennie": ("D", "P.13.3", "When:Window;Cond:Count(friendly,cond InArc(Each,Attacker,Turret))>=1;Step:DiceAdd(Focus)", "Window:ModifyDefenseDice", ""),
    "vennie-evacuationofdqar": ("D", "P.13.3", "When:Window;Cond:Count(friendly,cond InArc(Each,Attacker,Turret))>=1;Step:DiceChange(Focus->Evade)", "Window:ModifyDefenseDice", ""),
    "viktorhel": ("D", "P.13.3", "When:Event;Mode:Must;NEW:Num::DiceRolled(obrona)!=2;Step:Gain(Attacker,Stress)", "Ev:Defended", ""),
    "vimoradi": ("D", "P.13.2", "When:Setup;Mode:Must;Target(enemy);Step:Condition(Assign,compromisingintel)", "Setup", ""),
    "volandas": ("D", "P.13.1", "When:Event;Cond:Maneuver(red,full);Target(enemy 1-1);Step:Gain(Target,Strain);Step:May(Remove Stress)", "Ev:ManeuverExecuted", ""),
    "wattambor": ("D", "P.13.3", "When:Window;Cond:Attack(Primary);Step:DiceReroll(Count friendly calculating 1-1 od Defender);Step:DiceReroll(max Num)", "Window:ModifyAttackDice", ""),
    "whirlwind": ("D", "P.13.1", "When:Window;Step:ChooseNumber;Step:Remove(Jam,Chosen);Step:May(Gain Focus Count)", "Window:BeforeEngage", "P-D14 pkt 12"),
    "wilsateshlo": ("D", "P.13.3", "When:Event;Mode:Must;Cond:Attack(faceup dealt);Step:ChooseBy(Defender,[ChooseCard+Lose],[Gain Strain])", "Ev:AttackEnd", "P-D14 pkt 12; \"dealt a faceup damage card\" w tym ataku: pole Cond::Attack"),
    "wrath": ("D", "P.13.3", "When:Event;Cond:Attack(bullseye);Cond:HasToken(non-lock red|orange,>=,1);Step:BonusAttack;NEW:Step::BonusAttack.exclude(Defender)", "Ev:AttackEnd", "\"Bullseye Arc attack\" = Attack.bullseye (zalozenie)"),
    "wrobietyce": ("D", "P.13.3", "When:Event;Mode:Must;Cond:Attack(range 1);NEW:Cond::Attack.modified;Step:Gain(Attacker,Deplete)", "Ev:Defended", ""),
    "zamwesell": ("S", "P.13.5", "When:Setup;Step:Lose(Charge,2);When:Phase;Step:Special(stan tajny)", "Setup;Phase(System,During)", "S: stan przypisany zakryty, commit/ujawnienie (P-D14 pkt 12)"),
    "zaribangel": ("D", "13", "Passive;NEW:Hook::ActAfterPartialManeuver", "Hook:ActAfterPartialManeuver(etap 13)", "najechanie: etap 13"),
    "zayversio": ("D", "P.13.3", "When:Window;Cond:Damaged(Attacker);Step:DiceReroll(1)", "Window:ModifyDefenseDice", ""),
    "zeta5-evacuationofdqar": ("D", "P.13.3", "When:Window;Mode:Must;Cond:Counter(Shield,=,0);Cond:Initiative(Defender,>,Num:Initiative(P.13.0)(This));Step:DiceAdd(Focus)", "Window:ModifyAttackDice", ""),
    "zizitlo": ("D", "P.13.1", "When:Event x2;Cost:Charge;Step:Choose([Gain Focus],[Gain Evade])", "Ev:AttackEnd;Ev:Defended", "w abilities.json: fala W0"),
    "zizitlo-evacuationofdqar": ("D", "P.13.1", "When:Event x2;Cost:Charge;Step:Choose([Gain Focus],[Gain Evade])", "Ev:AttackEnd;Ev:Defended", "tekst jak zizitlo (spacja w 1[Charge]), bez same_as"),
    "zoriibliss": ("D", "P.13.2", "When:Event;Subject:Any(1-1);Cond:HasAction(This,EvAction);Cost:Charge;Step:GrantAction(ta sama akcja,color Red);NEW:GrantAction.filter::EvAction", "Ev:ActionPerformed", "\"during its Perform Action step\": akcja z kroku akcji, nie z karty"),
    "zuckuss": ("D", "P.13.3", "When:Window;Cond:Attack(Primary);Step:AttackDiceMod(1);Step:DefenseDiceMod(1)", "Window:BeforeAttackRoll", ""),
}

# Karty z abilities.json, ktore mieszcza sie w P.13.1: fala W0 zamiast W1.
W0 = {"niennunb", "zizitlo"}


def main():
    with open(PATH, encoding="utf-8", newline="") as f:
        rows = list(csv.DictReader(f))
        fields = list(rows[0].keys())
    seen = set()
    for r in rows:
        x = r["xws"]
        if MARK in r["uwaga"]:
            r["uwaga"] = r["uwaga"].split(MARK)[0]
        elif r["uwaga"].startswith("krok2: "):
            r["uwaga"] = ""
        if r["same_as"]:
            continue
        if not r["tekst"]:
            r["klasa"], r["potrzeby"], r["zdarzenia"], r["etap_silnika"], r["fala"] = "N", "", "", "", ""
            r["uwaga"] = (r["uwaga"] + MARK if r["uwaga"] else "krok2: ") + "N: brak zdolnosci"
            continue
        if x not in T:
            sys.exit("brak klasyfikacji: " + x)
        seen.add(x)
        klasa, etap, potrzeby, zdarzenia, uw = T[x]
        # "if there is at least 1 / no ship ...": Cond nie ma porownania liczby (Num) z liczba;
        # Count(ShipSet) jest tylko w Num, wiec kazdy warunek na liczbe statkow potrzebuje NumCmp.
        if "Cond:Count(" in potrzeby and "NEW:Cond::NumCmp" not in potrzeby:
            potrzeby += ";NEW:Cond::NumCmp"
        if klasa == "S":
            fala = "W8"
        elif klasa == "N":
            fala = ""
        else:
            fala = "W0" if x in W0 else FALA[etap]
        r["klasa"] = klasa
        r["potrzeby"] = potrzeby
        r["zdarzenia"] = zdarzenia
        r["etap_silnika"] = "14" if etap == "14d" else etap
        r["fala"] = fala
        if uw:
            r["uwaga"] = (r["uwaga"] + MARK if r["uwaga"] else "krok2: ") + uw
    extra = set(T) - seen
    if extra:
        sys.exit("klasyfikacja bez wiersza: " + ", ".join(sorted(extra)))
    with open(PATH, "w", encoding="utf-8", newline="") as f:
        w = csv.DictWriter(f, fieldnames=fields, lineterminator="\n")
        w.writeheader()
        w.writerows(rows)


if __name__ == "__main__":
    main()
