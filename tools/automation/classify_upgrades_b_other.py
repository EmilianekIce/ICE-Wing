# PLAN.md P.14.0 krok 2: klasyfikacja docs\automation\upgrades-b.csv i docs\automation\other.csv.
# Uruchamianie z korzenia repo: python -I tools/automation\classify_upgrades_b_other.py
# Wypełnia kolumny klasa, potrzeby, zdarzenia, etap_silnika, fala oraz dopisuje do `uwaga`
# (po " ; krok2: "). Wiersze z same_as zostają bez zmian. Ponowne uruchomienie daje ten sam wynik
# (dopisek krok2 jest zastępowany, nie doklejany drugi raz).
#
# Słownik: P-D14 (PLAN.md) i typy w icewing-core\src\ability.rs z P.13.0 (w toku). Nazwy w
# `potrzeby` to warianty słownika (`Typ.Wariant`), nowe pojęcia jako `NEW:<Typ>.<nazwa>`.
# Etap -> fala domyślnie: P.13.1 W1, P.13.2 W2, P.13.3 W3, P.13.4 W4, 13 W5, 14 W6 (ruch),
# urządzenia W7 (podawane jawnie), S i dokowanie W8, 15 W9, N "-".
import csv
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
FILES = ["upgrades-b.csv", "other.csv"]
WAVE = {"P.13.1": "W1", "P.13.2": "W2", "P.13.3": "W3", "P.13.4": "W4", "13": "W5", "14": "W6",
        "15": "W9", "P.13.5": "W8"}
TAG = "krok2: "

C = {}


def k(xws, klasa, potrzeby="", zdarzenia="", etap="", fala=None, uwaga=""):
    assert xws not in C, xws
    if klasa == "N":
        etap, fala = etap or "-", fala or "-"
    elif klasa == "S":
        fala = fala or "W8"
        assert uwaga.startswith("S:"), xws
    else:
        fala = fala or WAVE[etap]
    C[xws] = (klasa, potrzeby, zdarzenia, etap, fala, uwaga)


# ---------------------------------------------------------------- upgrades-b.csv
k("ablativeplating", "D", "When.Event;Cost.Charge;NEW:Step.PreventDamage", "Ev.ObstacleHit;Ev.Detonated", "14", "W7",
  "zastąpienie obrażeń przed zadaniem (jak ReplaceEvent, ale dla obrażeń)")
k("acceleratedsensorarray-tech", "D", "When.Window;NEW:Cond.RevealedManeuver;NEW:Cond.Maneuver.extra;Step.If;Step.DiceReroll", "Window.ModifyAttackDice;Window.ModifyDefenseDice", "P.13.3",
  uwaga="manewr ujawniony w tej rundzie czytany w walce (Cond.Maneuver jest tylko z momentu)")
k("adaptablepowersystems-modification", "D", "When.Event;When.Window;Cond.Maneuver;NEW:Cond.ActionColor;Cost.Charge;Step.Gain;Step.Remove", "Ev.ManeuverExecuted;Ev.ActionPerformed;Window.BeforeEngage", "P.13.1",
  uwaga="3 zdolności (manewr / akcja / przed walką)")
k("advancedoptics", "D", "When.Window;Cost.Token;Step.DiceChange", "Window.ModifyAttackDice", "P.13.3")
k("advancedslam", "D", "When.Event;Cond.EvAction;Cond.Maneuver;Step.GrantAction;NEW:GrantFilter.White", "Ev.ActionPerformed", "14",
  uwaga="SLAM = akcja z ruchem (etap 14)")
k("advancedwarningsystems-modification", "D", "When.Event;Cond.Is;NEW:Cond.HasLockOn;Num.Count;Step.GrantAction", "Ev.AttackDeclared", "P.13.3",
  uwaga="namierzenie trzymane przez inny przyjazny statek")
k("afterburners", "D", "When.Event;Cond.Maneuver;Cost.Charge;Step.GrantAction(Boost,even_stressed)", "Ev.ManeuverExecuted", "14")
k("agilegunner", "D", "When.Phase;NEW:Step.RotateTurret", "Phase.End.During", "P.13.2",
  uwaga="obrót wskaźnika wieżyczki bez akcji (RotateTurret istnieje w rdzeniu jako akcja gry, etap 11)")
k("ahsokatano", "D", "When.Event;Cost.Force;TargetSpec(arc Firing);Step.GrantAction(Kinds Focus,Red,even_stressed)", "Ev.ManeuverExecuted", "P.13.2")
k("airencracken-battleoverendor", "D", "When.Event;Cond.Attack(hit);Step.Gain;Step.BonusAttack", "Ev.Defended", "P.13.3")
k("alpha3bbesh", "D", "When.Window;Cond.Attack;Cost.LockOn;Step.Choose;Step.DiceChange", "Window.ModifyAttackDice", "P.13.3",
  uwaga="blank albo focus -> hit jako Choose z dwóch DiceChange")
k("alpha3eesk", "D", "When.Window;Cond.Attack;Cost.Charge;NEW:AttackFlag.CritsToIon", "Window.BeforeAttackRoll", "P.13.3",
  uwaga="jeśli NEW < 3 kart w całym spisie: S (skutek krytów jako jony)")
k("andrasta", "N", uwaga="sama budowa listy (slot)")
k("angleddeflectors", "N", uwaga="tekst fabularny; statystyki z danych karty")
k("automatedloaders-legendsandrelics", "D", "When.Event;Cond.Attack;Cost.Charge;Step.GrantAction(Kinds Reload)", "Ev.AttackEnd", "P.13.3")
k("automatedtargetpriority", "D", "Passive;When.Event;When.Window;Step.CardToken", "Hook.MustTargetClosest;Ev.AttackMissed;Window.BeforeEngage", "P.13.4",
  uwaga="próbka P-D14 pkt 12")
k("b6bladewingprototype", "N", uwaga="sama budowa listy (slot)")
k("battlemeditation", "S", "When.Event;Step.Special", "Ev.ActionPerformed", "P.13.5",
  uwaga="S: zmienia przebieg trwającej akcji Coordinate (drugi cel tego samego typu, ta sama akcja, zakaz limited) - jak maul")
k("bb8", "D", "When.Phase;Cost.Charge;Step.GrantAction(Kinds BarrelRoll,Boost)", "Phase.System.During", "14")
k("bb8-astromech", "D", "When.Phase;When.Window;Cost.Charge;Step.GrantAction(Kinds BarrelRoll,Boost);Step.Gain;Step.May;Step.Remove", "Phase.System.During;Window.BeforeEngage", "14")
k("bbastromech", "D", "When.Phase;Cost.Charge;Step.GrantAction(Kinds BarrelRoll)", "Phase.System.During", "14")
k("beskarreinforcedplating", "D", "When.Event;Cond.InArc(Attacker);Step.Choose;Cost.Charge;NEW:Step.ReplaceDamageCard", "Ev.DamageCardDealt", "P.13.3",
  uwaga="przed rozdaniem odkrytej karty: zakryta albo odrzucona")
k("biohexacryptcodes", "S", "Cost.LockOn;Step.Special", "Ev.ActionPerformed", "P.13.5",
  uwaga="S: zmienia wybór celu trwającej akcji Coordinate/Jam (cel z namierzenia bez limitu zasięgu)")
k("bistan", "D", "When.Event;Cond.Attack;Cond.HasToken;Step.BonusAttack;NEW:BonusAttack.arc;NEW:Cond.AttackHistory", "Ev.AttackEnd", "P.13.3",
  uwaga="cel nieatakowany w tej rundzie")
k("blackone", "D", "When.Event;Mode.Must;Cond.EvAction;Step.Lose;Step.May;Step.Gain;Step.Remove;Passive;NEW:Hook.ActionForbid", "Ev.ActionPerformed", "14")
k("blackone-title", "D", "When.Event;Mode.Must;Cond.EvAction;Step.Lose;Passive;NEW:Hook.ActionForbid", "Ev.ActionPerformed", "14")
k("blacksquadronr4-astromech", "D", "When.Event;Cond.Maneuver;Cost.Charge;Step.Remove;Num.Tokens", "Ev.ManeuverExecuted", "P.13.1")
k("blazerbomb", "D", "When.Phase;Cost.Charge;Step.Drop", "Phase.System.During", "14", "W7",
  uwaga="program urządzenia: other.csv blazerbomb")
k("bobafett-gunner", "D", "When.Window;Num.Count;NEW:ArcSel.AttackArc;Step.DiceChange", "Window.ModifyAttackDice", "P.13.3")
k("bombletgenerator", "D", "When.Phase;Cost.Charge;Cost.Shield;Step.Drop;Step.Recover", "Phase.System.During;Phase.Activation.Start", "14", "W7")
k("bossk", "D", "When.Event;Mode.Must;Cond.Attack;Cond.Stressed;Step.Gain;Step.BonusAttack", "Ev.AttackMissed", "P.13.3",
  uwaga="próbka P-D14 pkt 12")
k("brilliantevasion", "D", "When.Window;Cond.InArc;Cost.Force;Step.DiceChange", "Window.ModifyDefenseDice", "P.13.3")
k("bt1", "D", "When.Window;Step.DiceChange;Num.Tokens;NEW:DiceChange.countNum", "Window.ModifyAttackDice", "P.13.3",
  uwaga="DiceChange.count to u8, tu liczba z żetonów obrońcy")
k("burnoutthrusters", "D", "When.Event;Mode.Must;Cond.EvAction;Step.Lose;Step.May;Step.Gain;Step.Remove;Passive;NEW:Hook.ActionForbid", "Ev.ActionPerformed", "14")
k("c110p", "D", "When.Setup;When.Event;When.Phase;Cond.Maneuver;Cost.Charge;Step.GrantAction(Kinds Evade,Red,even_stressed);Step.If;Cond.Counter;Step.Flip", "Ev.ManeuverExecuted;Phase.End.During", "P.13.2",
  uwaga="Setup: equip faceup = dane karty")
k("c110p-sideb", "D", "When.Event;Mode.Must;Cond.Maneuver;TargetSpec(range 0-1);Step.Gain", "Ev.ManeuverExecuted", "P.13.1",
  uwaga="Must z celem = obowiązek gracza")
k("calibratedlasertargeting", "D", "When.Window;Mode.Must;Cond.Attack;Cond.InArc;Step.DiceAdd", "Window.ModifyAttackDice", "P.13.3",
  uwaga="obowiązkowa modyfikacja kości: Must w oknie kości (do potwierdzenia w P.13.3)")
k("chaffparticles-battleoverendor", "D", "When.Window;Cost.DieResult;Step.Remove", "NEW:Window.Neutralize", "P.13.3")
k("chopper", "D", "When.Action;Step.ChooseCard;CardSel.Upgrade(HasNonRecurring,BelowMax);Cost.ChargeOf;Cost.Shield;Step.Recover;Step.Lose", "", "P.13.1")
k("clonecaptainrex", "D", "When.Window;Cost.DieResult;Step.ForEach;Step.May;Step.Gain;Step.GrantAction", "Window.ModifyAttackDice", "P.13.3",
  uwaga="próbka P-D14 pkt 12")
k("clonecommandercody", "D", "When.Event;Mode.Must;NEW:Cond.AttackCancelledHits;Step.Gain", "Ev.AttackMissed", "P.13.3",
  uwaga="liczba trafień zneutralizowanych w ataku; jeśli NEW < 3 kart: pole w Cond.Attack")
k("clustermines", "D", "When.Phase;Cost.Charge;Step.Drop", "Phase.System.During", "14", "W7",
  uwaga="ładunki nieodnawialne = dane karty")
k("compassion", "D", "When.Event;Cost.Force;NEW:CardSel.DamageTrait;NEW:Step.ReplaceDamageCard;NEW:Step.DealDamageCard;Step.If;NEW:Num.DamageCards;Step.Recover", "Ev.DamageCardDealt", "P.13.2")
k("computerassistedhandling-battleoverendor", "D", "When.Event;Cond.Maneuver;Cost.Charge;Step.GrantAction(Kinds Boost,BarrelRoll)", "Ev.ManeuverExecuted", "14")
k("concussionbombs", "D", "When.Phase;Mode.Must;Cond.Counter;NEW:Num.ChargeMax;Cost.Charge;Step.Drop", "Phase.System.During", "14", "W7",
  uwaga="Must gdy ładunek nieaktywny, inaczej May (dwie zdolności)")
k("connernets", "D", "When.Phase;Cost.Charge;Step.Drop", "Phase.System.During", "14", "W7")
k("contingencyprotocol-siegeofcoruscant", "D", "When.Event;TargetSpec;NEW:Cond.HasCard;Step.GrantAction(Any,even_stressed)", "Ev.ShipDestroyed", "P.13.2")
k("dauntless", "D", "When.Event;Cond.Maneuver(full false);Step.GrantAction(OnBarOf,Red);NEW:GrantFilter.White", "Ev.ManeuverExecuted;Ev.Bumped", "13",
  uwaga="częściowy manewr = najechanie (etap 13)")
k("dedicatedgunners-gunner", "D", "When.Window;When.Event;Cond.Attack;Cond.InArc;Cost.Token;Step.AttackDiceMod;Step.BonusAttack;NEW:BonusAttack.arc;NEW:Cond.AttackHistory", "Window.BeforeAttackRoll;Ev.AttackEnd", "P.13.3")
k("delayedfuses", "D", "When.Event;NEW:Step.Fuse", "Ev.DeviceDropped", "14", "W7")
k("delta7b", "N", uwaga="tekst fabularny; statystyki z danych karty")
k("dengar", "D", "When.Event;Cond.InArc;Cost.Charge;Step.ChooseBy;Step.Remove;Step.Roll;Step.If;Cond.Rolled;Step.Damage", "Ev.Defended", "P.13.2")
k("deuteriumpowercells", "D", "When.Phase;When.Event;Cond.EvToken;Cond.Stressed;Cost.Charge;Step.Gain;Step.Recover;Step.ReplaceEvent", "Phase.System.During;Ev.TokenGained", "P.13.2",
  uwaga="REPLACE dla TokenGained (P.13.2)")
k("drk1probedroids", "D", "When.Phase;Cost.Charge;Step.Drop;Step.Launch", "Phase.End.During", "14", "W7",
  uwaga="program zdalnego: other.csv drk1probedroid")
k("dropseatbay", "D", "Passive;NEW:Hook.DropTemplate", "", "14", "W7")
k("dt798", "D", "When.Phase;TargetSpec(arc Firing);Step.Gain;When.Window;Step.DiceReroll;Num.Count;NEW:ArcSel.AttackArc", "Phase.Engagement.Start;Window.ModifyAttackDice", "P.13.3")
k("electronicbaffle", "D", "When.Phase;Step.Damage;Step.Remove", "Phase.End.During", "P.13.2",
  uwaga="obrażenie jako krok (Damage tworzy obowiązek)")
k("electroprotonbomb", "D", "When.Phase;Cost.Charge;Step.Drop;NEW:Step.Fuse", "Phase.System.During", "14", "W7")
k("engineupgrade", "N", uwaga="tekst fabularny; akcja z danych karty")
k("enhancedjammingsuite", "D", "Passive;NEW:Hook.JamTargets;When.Window;Cond.HasToken;Num.Count;NEW:ArcSel.AttackArc;Step.DefenseDiceMod", "Window.BeforeAttackRoll", "P.13.4",
  uwaga="zagłuszanie siebie/przyjaznych; jeśli NEW < 3 kart: S")
k("evasionsequence7-siegeofcoruscant", "D", "Passive;Hook.ActionColor;NEW:Cond.ObstacleInRange", "", "13")
k("experimentalscanners-tech", "D", "Passive;Hook.LockRange;NEW:Hook.LockRangeMin", "", "P.13.4",
  uwaga="Passive.value (i8) nie niesie min i max zasięgu")
k("extrememaneuvers", "D", "NEW:Hook.ActionTemplate;Cost.Force", "", "14")
k("ezrabridger", "D", "When.Event;Cond.Attack;Cost.Force;Step.BonusAttack;NEW:BonusAttack.arc;NEW:Cond.AttackHistory;When.Window;Cond.Stressed;Step.DiceReroll", "Ev.AttackEnd;Window.ModifyAttackDice", "P.13.3",
  uwaga="przerzut tylko w ataku dodatkowym z tej karty (pole bonus ataku)")
k("fennecshand-gunner", "D", "Passive;NEW:Passive.Aura;NEW:Cond.HasLockOn;Hook.AttackDice;Hook.DefenseDice", "", "P.13.4",
  uwaga="hak zmienia kości przeciwnika z karty tego statku")
k("ferrospherepaint", "D", "When.Event;Mode.Must;Cond.InArc;Step.ChooseBy;Step.Lock;Step.Gain", "Ev.LockAcquired", "P.13.2",
  uwaga="próbka P-D14 pkt 12")
k("fifthbrother", "D", "When.Window;Cost.Force;Step.DiceChange", "Window.ModifyAttackDice", "P.13.3")
k("finn", "D", "When.Window;Cond.Attack;Cond.InArc;Step.DiceAdd", "Window.ModifyAttackDice;Window.ModifyDefenseDice", "P.13.3")
k("firstorderordnancetech", "N", uwaga="tekst fabularny")
k("firstorderordnancetech-gunner", "D", "When.Event;Mode.Must;Cond.EvToken;Step.Gain;Passive;NEW:Hook.AttackWhileDisarmed;Cond.HasToken", "Ev.TokenGained", "P.13.4")
k("flightassistastromech-legendsandrelics", "D", "NEW:Hook.ActionTemplate;Cost.Charge;Hook.ActionColor", "", "14")
k("foresight", "D", "When.Event;Cost.Force;Step.BonusAttack(ThisCard,Ev);When.Window;Step.DiceChange;Step.AttackFlag(NoAttackMods)", "Ev.ManeuverExecuted;Window.ModifyAttackDice", "P.13.3",
  uwaga="atak dodatkowy w fazie aktywacji (poza Engage) - do sprawdzenia w P.13.3")
k("fuelinjectionoverride-battleoverendor", "D", "NEW:Hook.ActionTemplate;Cost.Charge", "", "14")
k("garsaxon-gunner", "D", "Passive;NEW:Hook.LockArc;When.Window;Cond.Attack;Cond.InArc;Cost.TokenOf;Step.AttackDiceMod;NEW:Num.AttackDiceCount", "Window.BeforeAttackRoll", "P.13.4",
  uwaga="ograniczenie łuku namierzenia; jeśli Hook.LockArc < 3 kart: S")
k("gauntlet", "D", "When.Phase;Cost.Charge;Step.Repair;NEW:CardSel.DamageTrait", "Phase.System.During", "P.13.2")
k("genius", "D", "When.Event;Cond.Maneuver;NEW:Cond.DroppedThisRound;Step.Drop", "Ev.ManeuverExecuted", "14", "W7")
k("ghost", "D", "Passive;NEW:Hook.Dock", "", "14", "W8", "dokowanie (DockingRule, etap 14)")
k("grapplingstruts", "S", "When.Setup;When.Event;Step.Flip;Step.Special", "Ev.Overlapped;Ev.ObstacleHit", "14",
  uwaga="S: typ przeszkody (asteroida/chmura), liczba przyjaznych przy przeszkodzie, pominięcie skutku najechania")
k("grapplingstruts-sideb", "S", "NEW:Hook.IgnoreObstacles;NEW:Hook.ActionForbid;When.Event;Step.Special;Step.Remove;Step.Rotate;Step.Flip", "Ev.DialRevealed;Ev.ManeuverExecuted", "14",
  uwaga="S: pominięcie kroku manewru przy przeszkodzie i obrót 90; maneuver_options w abilities.json częściowo")
k("graviticwell-legendsandrelics", "S", "When.Phase;Mode.Must;Step.ForEach;Step.Gain;Step.Special", "Phase.Engagement.Start", "P.13.5",
  uwaga="S: podmiana warunku w zdolności pilota ('defender is tractored' -> 'you are tractored'); pierwsza część D")
k("greedo", "D", "When.Window;Cost.Charge;Step.DiceChange;Mode.Must;Cond.Counter;Step.ChooseBy(Attacker)", "Window.ModifyAttackDice", "P.13.3",
  uwaga="druga część: opcja atakującego z karty obrońcy (Must w oknie)")
k("hansolo", "D", "When.Window;Passive;Hook.ExtraEngageStep;Step.BonusAttack;NEW:BonusAttack.arc;NEW:Cond.AttackHistory", "Window.AtInitiative(7)", "P.13.4",
  uwaga="jak corranhorn: dodatkowy krok walki 7")
k("hansolo-gunner", "D", "When.Window;Step.GrantAction(Kinds Focus,Red)", "Window.BeforeEngage", "P.13.2")
k("hate", "D", "When.Event;Mode.Must;Step.Recover;NEW:Num.EvAmount", "Ev.DamageSuffered", "P.13.1",
  uwaga="ile obrażeń w momencie")
k("havoc", "N", uwaga="sama budowa listy (sloty)")
k("heightenedperception", "D", "When.Phase;Cost.Force;Step.Timed", "Phase.Engagement.Start;Hook.EngageInitiative", "P.13.4",
  uwaga="próbka P-D14 pkt 12")
k("hotshotgunner", "D", "When.Window;Mode.Must;Cond.Attack;NEW:Cond.Attack.arc;Step.ChooseBy;Step.Remove", "NEW:Window.Neutralize", "P.13.3",
  uwaga="'after the Modify Defense Dice step' = przed neutralizacją")
k("houndstooth", "D", "Passive;NEW:Hook.Dock", "", "14", "W8", "dokowanie (DockingRule, etap 14)")
k("houndstooth-title", "D", "When.Window;Cond.HasToken;Cond.InArc(FullFront/FullRear);Step.If;Step.Choose;Step.DiceChange", "Window.ModifyAttackDice", "P.13.3")
k("hullupgrade", "N", uwaga="tekst fabularny; statystyki z danych karty")
k("hyperspacetrackingdata", "D", "When.Setup;Step.ChooseNumber;Step.Timed;NEW:Timed.valueNum;Mode.Must;Step.ForEach;Step.Choose;Step.Gain", "Hook.Initiative", "13",
  uwaga="inicjatywa przy rozstawieniu (etap 13); Timed.value to i8, tu liczba wybrana")
k("ig2000", "S", "Step.Special", "", "P.13.5",
  uwaga="S: statek ma programy pilotów innych statków z tym tytułem (kopiowanie programu przy imporcie)")
k("imperviumplating", "D", "When.Event;Cost.Charge;NEW:CardSel.DamageTrait;NEW:Step.ReplaceDamageCard", "Ev.DamageCardDealt", "P.13.2")
k("independentcalculations", "D", "NEW:Import.ReplaceShipAbility;When.Event;Cond.EvAction;NEW:Cond.ActionColor;Step.Gain;NEW:Cond.HasCard", "Ev.ActionPerformed", "P.13.1",
  uwaga="'treat as red' = stres po akcji; zakaz dla innych statków w programie networkedcalculations (Cond.HasCard)")
k("instinctiveaim", "D", "When.Window;Cost.Force;Step.Timed;NEW:Hook.IgnoreAttackReq", "Window.BeforeEngage", "P.13.4",
  uwaga="koszt przed deklaracją (brak okna w deklaracji); jeśli NEW < 3 kart: S")
k("integratedsfoils", "D", "Passive;Hook.ActionBarAdd(linked);Hook.AttackDice;Cond.Attack;Cond.InArc;When.Window;Step.Flip", "Window.BeforeActivate", "14",
  uwaga="beczka na pasku (etap 14)")
k("integratedsfoils-sideb", "D", "When.Window;Step.Flip", "Window.BeforeActivate", "P.13.1")
k("interceptbooster", "D", "When.Setup;Passive;Hook.ActionBarAdd(linked SLAM>Lock);When.Phase;Mode.Must;Step.Choose;Step.Gain;Step.Flip;Cond.Counter", "Phase.System.Start;Phase.End.End", "14",
  uwaga="SLAM (etap 14); 'unless you flip' wybiera właściciel")
k("interceptbooster-sideb", "N", uwaga="tekst fabularny (strona Detached bez zdolności)")
k("interferencearray-tech", "D", "When.Event;Cost.Charge;TargetSpec(from EvOther);Step.Gain", "Ev.Coordinated", "P.13.2")
k("ionbombs", "D", "When.Phase;Cost.Charge;Step.Drop", "Phase.System.During", "14", "W7")
k("ionmaneuveringjet-battleoverendor", "D", "When.Event;Cond.Maneuver;NEW:Cond.Maneuver.extra;Cost.Charge;Step.GrantAction(Any,even_stressed)", "Ev.ManeuverExecuted", "P.13.2")
k("k2b4", "D", "When.Window;Cond.Side;Cond.Range;Cost.TokenOf;Step.ChooseBy;Step.Gain;Step.DiceAdd", "Window.ModifyDefenseDice", "P.13.3")
k("kalani", "D", "When.Event;TargetSpec;Cond.InArc;Cost.Charge;Step.Lock;Step.Gain", "Ev.ManeuverExecuted", "P.13.2",
  uwaga="próbka P-D14 pkt 12")
k("kazsfireball", "S", "When.Setup;Step.Special;Passive", "", "P.13.5",
  uwaga="S: przeszukanie talii uszkodzeń (wybór karty zamiast losowania) + akcje kart uszkodzeń mimo jonizacji")
k("kraken", "D", "When.Phase;Step.ChooseShips(count 0-3);Step.ForEach;Step.Timed;NEW:Hook.KeepTokens", "Phase.End.During", "P.13.4")
k("l4er5", "D", "When.Phase;TargetSpec(arc Firing);Step.Transfer", "Phase.Engagement.Start", "P.13.1")
k("landingstruts", "S", "When.Setup;When.Event;Step.Flip;Step.Special", "Ev.Overlapped;Ev.ObstacleHit", "14",
  uwaga="S: jak grapplingstruts (typ przeszkody, liczba przyjaznych przy niej)")
k("landosmillenniumfalcon", "S", "NEW:Hook.Dock;Step.Special;Passive;Hook.AttackDice", "", "14",
  uwaga="S: tarcze zadokowanego promu liczone jak własne")
k("landosmillenniumfalcon-title", "D", "Passive;Hook.AttackDice;Cond.Attack;Cond.HasToken", "", "P.13.4")
k("lukeskywalker", "D", "When.Phase;Cost.Force;Step.Gain;NEW:Step.RotateTurret", "Phase.Engagement.Start", "P.13.2")
k("malice", "D", "When.Window;Cost.Force;Step.Choose;Step.DiceChange;Step.Later;NEW:Num.DamageDealtInAttack;NEW:CardSel.DamageTrait;Step.Recover", "Window.ModifyAttackDice;Ev.AttackEnd", "P.13.3")
k("mandalorianoptics", "D", "When.Phase;Cost.Charge;Step.Lock;TargetSpec(arc Front,obiekt);Passive;NEW:Hook.IgnoreObstruction;NEW:Cond.HasLockOn", "Phase.System.During", "13",
  uwaga="namierzenie obiektu (także przeszkody)")
k("maneuverassistmgk300", "D", "Passive;Hook.DialColor", "", "P.13.4")
k("manualailerons-tiephphantom", "D", "NEW:Hook.ActionTemplate;Cost.Charge", "Ev.Decloaked", "14",
  uwaga="szablon odsłonięcia z maskowania")
k("marauder", "D", "When.Window;Cond.Attack;NEW:Cond.Attack.arc;Step.DiceReroll", "Window.ModifyAttackDice", "P.13.3")
k("migsmayfeld", "D", "When.Event;NEW:Cond.Attack.arc;Step.BonusAttack;NEW:BonusAttack.arc;Cond.Is;Cond.HasToken", "Ev.AttackEnd", "P.13.3")
k("millenniumfalcon", "D", "When.Window;Cond.HasToken;Step.DiceReroll", "Window.ModifyDefenseDice", "P.13.3")
k("millenniumfalcon-battleoverendor", "D", "When.Window;Cond.HasToken;Step.DiceReroll", "Window.ModifyAttackDice;Window.ModifyDefenseDice", "P.13.3")
k("misthunter", "N", uwaga="sama budowa listy (slot)")
k("misthunter-title", "D", "When.Event;Cond.Attack(Slot Cannon);Step.Gain;Step.BonusAttack", "Ev.AttackEnd", "P.13.3")
k("modifiedr4punit-battleoverendor", "D", "When.Event;Cond.Maneuver;Cost.Charge;Step.Timed;Hook.DialColor", "Ev.DialRevealed", "P.13.4",
  uwaga="'while you execute that maneuver' = Timed do końca fazy")
k("moldycrow", "D", "Passive;NEW:Hook.KeepTokens", "", "P.13.4",
  uwaga="broń przednia 3 z danych karty (import), nie program")
k("munitionsfailsafe", "D", "When.Window;Cond.Attack;Step.AttackFlag(CancelAllResults);Step.Recover;NEW:CardSel.AttackWeapon", "Window.ModifyAttackDice", "P.13.3",
  uwaga="ładunek wraca na kartę broni tego ataku")
k("nightbrother", "D", "When.Event;Cond.Maneuver;Cond.Stressed;Cost.Charge;Step.Choose;Step.Gain", "Ev.DialRevealed", "P.13.1")
k("os1arsenalloadout", "D", "Passive;NEW:Hook.AttackWhileDisarmed;NEW:Hook.NoLockSpend;Cond.HasToken", "", "P.13.4")
k("outrider", "D", "Passive;Hook.AttackDice;Cond.Attack(range,obstructed);When.Window;Step.DiceChange", "Window.ModifyDefenseDice", "P.13.4",
  uwaga="przesłonięcie przez przeszkodę: Cond.Attack.obstructed (zakładam, że jest przed etapem 13)")
k("overdrivethruster", "D", "Passive;NEW:Hook.ActionTemplate", "", "14")
k("paigetico", "D", "When.Event;Cond.Attack;Step.Choose;Step.Drop;NEW:Step.RotateTurret", "Ev.AttackEnd;Ev.ShipDestroyed", "14", "W7")
k("paigetico-gunner", "D", "Passive;NEW:Hook.AttackWhileDisarmed;When.Event;Step.Choose;Step.Drop;NEW:Step.RotateTurret", "Ev.AttackEnd", "14", "W7")
k("patience", "D", "When.Phase;Num.Count;Step.Gain;Step.Recover", "Phase.Engagement.Start", "P.13.1")
k("patternanalyzer", "D", "When.Window;Cond.Maneuver;Step.GrantAction(Any)", "NEW:Window.BeforeCheckDifficulty", "P.13.2",
  uwaga="akcja przed sprawdzeniem trudności manewru; jeśli NEW < 3 kart: S")
k("phantom", "D", "Passive;NEW:Hook.Dock", "", "14", "W8", "dokowanie w zasięgu 0-1 (etap 14)")
k("pivotwing", "D", "Passive;Hook.DefenseDice;When.Event;Cond.Maneuver;NEW:Cond.Maneuver.extra;Step.Choose;Step.Rotate;When.Window;Step.Flip", "Ev.ManeuverExecuted;Window.BeforeActivate", "14")
k("preciseastromech-battleofyavin", "D", "When.Event;Cost.Charge;Step.GrantAction(Kinds Lock,Red)", "Ev.ActionPerformed", "P.13.2")
k("precisionholotargeter-tech", "D", "Passive;NEW:Passive.Aura;Hook.DefenseDice;Cond.Attack;Cond.InArc", "", "P.13.4")
k("precisionionengines", "D", "When.Event;Cond.Maneuver;NEW:Cond.Maneuver.extra;Cost.Charge;NEW:Step.SetManeuver", "Ev.DialRevealed", "14",
  uwaga="maneuver_options w abilities.json już są; koszt ładunku w programie")
k("precognitivereflexes", "D", "When.Event;Cost.Force;Step.Choose;Step.GrantAction(Kinds BarrelRoll/Boost);Step.If;Cond.HasAction;Step.Gain;Step.Timed;NEW:Hook.ActionForbid", "Ev.DialRevealed", "14",
  uwaga="zakaz dalszych akcji: Timed do końca fazy (przybliżenie 'during your activation')")
k("predictiveshot", "D", "When.Event;Cond.InArc;Cost.Force;NEW:AttackFlag.DefenseDiceCapHits", "Ev.AttackDeclared", "P.13.3",
  uwaga="jeśli NEW < 3 kart: S (limit kości obrony = trafienia)")
k("primedoverdrivethrusters-tech", "D", "Passive;NEW:Hook.ActionTemplate;When.Event;Step.Gain;Step.Remove", "Ev.ActionPerformed", "14")
k("primedthrusters", "D", "Passive;Hook.ActWhileStressed;Cond.HasToken", "", "14")
k("protonbombs", "D", "When.Phase;Cost.Charge;Step.Drop", "Phase.System.During", "14", "W7")
k("proximitymines", "D", "When.Phase;Cost.Charge;Step.Drop", "Phase.System.During", "14", "W7")
k("punishingone", "D", "Passive;Hook.AttackDice;Cond.Attack;Cond.InArc", "", "P.13.4")
k("q7astromech", "D", "Passive;NEW:Hook.IgnoreObstacles", "", "14",
  uwaga="tylko przy beczce/doładowaniu")
k("r0astromech-astromech", "D", "When.Event;Cond.Maneuver;Step.Timed;Hook.DialColor;Step.Later;Step.Gain", "Ev.DialRevealed;Ev.ManeuverExecuted", "P.13.4")
k("r1j5", "S", "Passive;Hook.ActWhileStressed;Step.Special", "", "P.13.5",
  uwaga="S: akcje kart uszkodzeń mimo stresu + ponowna naprawa tej samej karty po naprawie")
k("r2a3-battleofyavin", "D", "When.Event;Cost.Charge;Step.Gain;Step.Recover", "Ev.DialRevealed", "P.13.1",
  uwaga="wzorzec F1 (r2astromech: same_as)")
k("r2a3-battleoverendor", "D", "When.Event;Cost.Charge;TargetSpec;Step.Lock", "Ev.ActionPerformed", "P.13.2")
k("r2a6", "D", "When.Event;NEW:Step.SetManeuver", "Ev.DialRevealed", "14",
  uwaga="zmiana tarczy (prędkość +-1); albo maneuver_options z kodu")
k("r2c4", "D", "When.Window;Cost.Token;Step.DiceChange", "Window.ModifyAttackDice", "P.13.3")
k("r2d2-republic", "D", "When.Event;Cost.Charge;Step.Gain;Step.Choose;Step.Repair;Step.Recover;Step.Remove(urządzenie)", "NEW:Ev.Activated", "14", "W7",
  uwaga="'after you activate'; zdjęcie urządzenia (etap 14)")
k("r2d2-resistance", "D", "When.Phase;Cost.Charge;Cost.Shield;Step.Remove;Cond.Counter;Step.Recover;Step.Gain", "Phase.End.During", "P.13.1")
k("r2g8-astromech", "D", "When.Event;Cond.Attack;Cost.Charge;TargetSpec(from Defender);Step.Gain", "Ev.AttackEnd", "P.13.3")
k("r2ha", "D", "When.Window;Cost.LockOn;Step.DiceReroll", "Window.ModifyDefenseDice", "P.13.3")
k("r3astromech", "D", "Passive;NEW:Hook.MaxLocks;When.Event;Cond.EvAction;Step.Lock", "Ev.ActionPerformed", "P.13.4",
  uwaga="dwa namierzenia naraz (punkt zaczepienia w zasadach)")
k("r4astromech", "D", "Passive;Hook.DialColor", "", "P.13.4")
k("r4b11", "D", "When.Window;Cost.TokenOf;Step.DiceReroll", "Window.ModifyDefenseDice", "P.13.3")
k("r4p17", "D", "When.Event;Cond.Maneuver;Cost.Charge;Step.GrantAction(Any,even_stressed)", "Ev.ManeuverExecuted", "P.13.2")
k("r4p17-siegeofcoruscant", "D", "When.Event;Cond.Not(Is Defender);Cost.Charge;Step.Gain;NEW:Step.ReplaceDamageCard", "Ev.DamageCardDealt", "P.13.2")
k("r4p44", "D", "When.Event;Mode.Must;Cond.Maneuver;Num.Count;Step.Gain", "Ev.ManeuverExecuted", "P.13.1")
k("r4pastromech", "D", "When.Event;Cond.Maneuver;Cost.Charge;Step.Timed;Hook.DialColor", "Ev.DialRevealed", "P.13.4")
k("r5astromech", "D", "When.Action;Cost.Charge;Step.Repair;NEW:CardSel.DamageTrait", "", "P.13.2")
k("r5p8", "D", "When.Window;Cond.InArc;Cost.Charge;Step.DiceReroll;Step.If;NEW:Cond.RerolledFace;Step.Damage", "Window.ModifyAttackDice", "P.13.3")
k("r5tk", "D", "Passive;NEW:Hook.AttackFriendly", "", "P.13.4",
  uwaga="jeśli NEW < 3 kart: S (atak na przyjaciół w targeting::declare)")
k("r5x3", "D", "When.Window;Cost.Charge;Step.Timed;NEW:Hook.IgnoreObstacles", "Window.BeforeActivate;Window.BeforeEngage", "13")
k("r6d8", "D", "When.Window;Step.DiceReroll;Num.Count;Cond.InArc", "Window.ModifyAttackDice", "P.13.3")
k("r7a7", "D", "When.Window;Cost.Charge;Step.DiceChange", "Window.ModifyAttackDice", "P.13.3")
k("r7t1-legendsandrelics", "N", uwaga="tekst fabularny")
k("razorcrest", "S", "When.Setup;When.Phase;Step.Special", "Phase.System.During", "P.13.5",
  uwaga="S: ukryta karta ulepszenia pod tytułem, wyposażenie w trakcie gry (informacja ukryta)")
k("repulsorliftengines-modification", "D", "NEW:Hook.ActionTemplate;Step.Gain", "", "14")
k("repulsorliftstabilizers", "D", "When.Setup;Passive;Hook.DialColor;When.Event;Cond.Maneuver;Step.Flip", "Ev.ManeuverExecuted", "P.13.4",
  uwaga="strona A")
k("repulsorliftstabilizers-sideb", "D", "When.Event;Mode.Must;Cond.Maneuver;NEW:Step.SetManeuver;Step.Flip", "Ev.DialRevealed;Ev.ManeuverExecuted", "14",
  uwaga="maneuver_options (ślizg) już w abilities.json; obowiązek wymaga SetManeuver")
k("retrofittedautothrusters-legendsandrelics", "D", "When.Event;Cond.Maneuver;NEW:Cond.Maneuver.extra;Cost.Charge;Step.GrantAction(Kinds BarrelRoll,even_stressed)", "Ev.ManeuverExecuted", "14")
k("rey-gunner", "D", "When.Window;Cond.InArc(Turret);Cost.Force;Step.Choose;Step.DiceChange", "Window.ModifyAttackDice;Window.ModifyDefenseDice", "P.13.3")
k("reysmillenniumfalcon", "D", "Passive;NEW:Hook.RedWhileStressed;Hook.ActWhileStressed;Cond.HasToken", "", "14",
  uwaga="Boost i Rotate Arc jako akcje (etap 14)")
k("roilinganger-legendsandrelics", "D", "When.Phase;Num.Count;Cond.InArc;Step.Gain;Step.Recover", "Phase.Engagement.Start", "P.13.1")
k("roilinganger-siegeofcoruscant", "D", "When.Phase;Num.Count;Cond.InArc;Step.Gain;Step.Recover", "Phase.Engagement.Start", "P.13.1")
k("sabinewren-gunner", "D", "When.Event;Cond.Attack(Special);Step.ChooseShips;NEW:TargetSpec.countNum;NEW:Num.DamageDealtInAttack;Step.ForEach;Step.Choose;Step.Remove", "Ev.AttackEnd", "P.13.3")
k("scimitar", "D", "When.Setup;Step.Perform(Cloak);When.Event;TargetSpec(arc Bullseye);Step.Gain", "Ev.Decloaked", "14")
k("seismiccharges", "D", "When.Phase;Cost.Charge;Step.Drop", "Phase.System.During", "14", "W7")
k("sense", "S", "When.Phase;Step.Choose;Cost.Force;Step.Special", "Phase.System.During", "P.13.5",
  uwaga="S: podgląd zakrytej tarczy przeciwnika tylko dla jednego gracza (informacja ukryta, fair.rs)")
k("sensitivecontrols", "D", "NEW:Import.ReplaceShipAbility;When.Phase;Step.GrantAction(Kinds BarrelRoll,Boost;Red)", "Phase.System.During", "14")
k("sensorbuoysuite", "D", "When.Setup;Step.Launch(zdalne);When.Window;TargetSpec(from zdalny);Step.Lock", "Window.BeforeEngage", "14", "W7",
  uwaga="rozstawienie zdalnych przy Setup; zasięg liczony od zdalnego (ShipRef dla obiektu)")
k("sensorjammer-battleofyavin", "D", "When.Window;NEW:Cond.HasLockOn;Num.Count;Step.DiceChange", "Window.ModifyAttackDice", "P.13.3")
k("sensorscramblers", "D", "When.Setup;Step.Gain;Passive;NEW:Hook.CannotBeLocked;When.Phase;Mode.Must;NEW:Step.Decloak;Step.Lose", "Phase.End.During;Ev.Decloaked", "14")
k("servomotorsfoils", "D", "Passive;Hook.ActionBarAdd(linked);Hook.AttackDice;Cond.Attack;When.Window;Step.Flip", "Window.BeforeActivate", "14")
k("seventhfleetgunner", "D", "When.Window;Cond.Side;Cond.InArc;Cost.Charge;Step.AttackDiceMod;NEW:Num.AttackDiceCount;When.Phase;Step.Gain;Step.Recover", "Window.BeforeAttackRoll;Phase.System.During", "P.13.3")
k("shadowcaster", "D", "When.Event;Mode.Must;Cond.Attack(hit);Cond.InArc;Step.Gain", "Ev.AttackEnd", "P.13.3")
k("shatteringshot", "D", "When.Window;Cond.Attack(obstructed);NEW:Cond.ObstacleInRange;Cost.Force;Step.DiceAdd", "Window.ModifyAttackDice", "13")
k("shieldupgrade", "N", uwaga="tekst fabularny; statystyki z danych karty")
k("skilledbombardier", "D", "Passive;NEW:Hook.DropTemplate", "", "14", "W7")
k("slavei", "D", "When.Event;Cond.Maneuver;NEW:Step.SetManeuver", "Ev.DialRevealed", "14",
  uwaga="maneuver_options w abilities.json już są")
k("slavei-swz82", "D", "When.Window;NEW:Cond.Attack.arc;Cond.InArc(FullRear);Step.DiceChange", "Window.ModifyAttackDice", "P.13.3")
k("soullessone", "D", "When.Window;Cond.InArc;Step.DiceReroll", "Window.ModifyDefenseDice", "P.13.3")
k("sparepartscanisters", "D", "When.Action;Cost.Charge;Step.ChooseCard;Step.Recover;Step.Drop;Step.Lock(Break)", "", "14", "W7")
k("specialforcesgunner", "D", "When.Window;NEW:Cond.Attack.arc;NEW:Cond.TurretFacing;Step.AttackDiceMod;When.Event;Step.BonusAttack;NEW:BonusAttack.arc", "Window.BeforeAttackRoll;Ev.AttackEnd", "P.13.3")
k("st321", "D", "When.Event;TargetSpec(from EvOther);Step.Lock", "Ev.Coordinated", "P.13.2")
k("stabilizedsfoils", "D", "Passive;Hook.ActionBarAdd(linked);When.Window;Cond.CritDamaged;Step.Flip", "Window.BeforeActivate", "14",
  uwaga="próbka P-D14 pkt 12; beczka na pasku (etap 14)")
k("stabilizedsfoils-sideb", "D", "When.Event;Cost.LockOn;Step.BonusAttack;NEW:Cond.AttackHistory;When.Window;Step.Flip", "Ev.AttackEnd;Window.BeforeActivate", "P.13.3",
  uwaga="pasek akcji strony B z tekstu strony A")
k("stabilizingastromech-battleoverendor", "D", "When.Event;Cond.Maneuver;Cost.Charge;Step.GrantAction(even_stressed);NEW:GrantFilter.White", "Ev.ManeuverExecuted", "P.13.2")
k("starboardthrusters-modification", "D", "When.Event;Cond.Maneuver;NEW:Cond.Maneuver.extra;Cost.Charge;Step.Timed;Hook.DialColor;Mode.Must;Step.Gain", "Ev.DialRevealed;Ev.ManeuverExecuted", "P.13.4",
  uwaga="czy tylko lewe manewry - do sprawdzenia w tekście karty")
k("staticdischargevanes", "D", "When.Event;Cond.EvToken;Cond.Stressed;TargetSpec;Step.Gain;Step.ReplaceEvent;Step.Damage", "Ev.TokenGained", "P.13.2",
  uwaga="próbka P-D14 pkt 12")
k("stealthdevice", "D", "Passive;Hook.DefenseDice;Cond.Counter;When.Event;Mode.Must;Step.Lose", "Ev.DamageSuffered", "P.13.4")
k("strutlockoverride-siegeofcoruscant", "D", "When.Window;Cost.Charge;Step.Timed;NEW:Hook.IgnoreObstacles", "Window.BeforeActivate", "13")
k("stygiumreserve-tiephphantom", "D", "When.Event;Cond.Maneuver;Cost.Charge;Step.GrantAction(Kinds Boost,even_stressed)", "Ev.ManeuverExecuted", "14")
k("supernaturalreflexes", "D", "When.Window;Cost.Force;Step.Choose;Step.GrantAction;Step.If;Cond.HasAction;Step.Damage", "Window.BeforeActivate", "14")
k("suppressivegunner", "D", "When.Window;Cost.DieResult;Step.ChooseBy;Step.Damage;Step.Gain", "Window.ModifyAttackDice", "P.13.3",
  uwaga="próbka P-D14 pkt 12")
k("swivelwing", "D", "When.Event;Cond.Maneuver;NEW:Cond.Maneuver.extra;Step.Choose;Step.Rotate;Step.Flip", "Ev.ManeuverExecuted", "14")
k("swivelwing-sideb", "D", "Passive;Hook.DefenseDice;When.Event;Cond.Maneuver;NEW:Cond.Maneuver.extra;Step.Flip", "Ev.ManeuverExecuted", "P.13.4")
k("synchronizedconsole", "D", "When.Event;TargetSpec;NEW:Cond.HasCard;Cond.Range;Cost.LockOn;Step.Lock", "Ev.AttackEnd", "P.13.2")
k("synchronizedhandling-tech", "D", "When.Window;Cost.Charge;Step.Gain;When.Event;Mode.Must;Cond.Maneuver;NEW:Cond.Maneuver.extra;Step.Recover", "Window.BeforeEngage;Ev.ManeuverExecuted", "P.13.1")
k("ta175", "D", "When.Event;Mode.Must;Cond.HasAction;Step.ForEach;Step.Gain", "Ev.ShipDestroyed", "P.13.2")
k("tacticalscrambler", "S", "Passive;Hook.DefenseDice;Step.Special", "", "13",
  uwaga="S: statek przesłaniający atak (geometria linii ataku przez statek)")
k("targetassistalgorithm-battleoverendor", "D", "When.Window;Mode.Must;Cond.HasToken;Num.Count;Step.Gain", "Window.BeforeEngage", "P.13.1")
k("targetassistmgk300", "D", "When.Window;Mode.Must;Cond.HasToken;Cond.Stressed;Num.Min;Num.Count;Step.Gain", "Window.BeforeEngage", "P.13.1")
k("targetingastromech-battleofyavin", "D", "When.Event;Cond.EvAction;Step.GrantAction(Kinds RotateArc,Red)", "Ev.ActionPerformed", "14",
  uwaga="Rotate Arc jako akcja (etap 14)")
k("targetingcomputer", "N", uwaga="tekst fabularny; akcja z danych karty")
k("targetingmatrix-battleoverendor", "D", "When.Window;Cost.DieResult;Step.Later;Step.Gain", "NEW:Window.Neutralize;Ev.AttackEnd", "P.13.3")
k("targetingmatrix-legendsandrelics", "D", "When.Window;Cost.DieResult;Step.Later;Step.Gain", "NEW:Window.Neutralize;Ev.AttackEnd", "P.13.3")
k("targetingrelay-legendsandrelics", "D", "When.Event;Cond.Range;Cond.Side;Cost.Charge;Step.Gain;Step.May", "Ev.LockAcquired", "P.13.2")
k("targetingrelay-tech", "D", "When.Event;Cond.Range;Cond.Side;Cost.Charge;Step.Gain;Step.May", "Ev.LockAcquired", "P.13.2")
k("targetingsynchronizer", "D", "Passive;NEW:Passive.Aura;NEW:Hook.IgnoreAttackReq;Cost.LockOn(jako warunek)", "", "P.13.4",
  uwaga="reguła dla innego przyjaznego statku; namierzenie tej karty jako warunek (Cond.CanPay LockOn)")
k("thermaldetonators", "D", "When.Phase;Cost.Charge;Step.ChooseNumber;Step.Drop;When.Event;Mode.Must;Cond.EvAction;Step.Recover", "Phase.System.During;Ev.ActionPerformed", "14", "W7")
k("threatsensors-tech", "D", "When.Window;Cond.Stressed;Step.DiceReroll;NEW:DiceReroll.faces", "Window.ModifyDefenseDice", "P.13.3",
  uwaga="przerzut tylko wyniku focus")
k("tibersaxon", "D", "When.Event;Cond.Attack(hit,range);Cond.CritDamaged;Step.ChooseNumber;Step.Lose;Step.Gain;Num.Chosen", "Ev.AttackEnd", "P.13.3")
k("tiedefenderelite", "D", "Passive;Hook.DialColor;NEW:Import.ReplaceShipAbility;When.Event;Cond.Attack;Cond.CanPay;Step.BonusAttack", "Ev.AttackEnd", "P.13.4")
k("tobiasbeckett-gunner", "D", "When.Window;Cond.Stressed;Step.DiceReroll;Step.If;NEW:Cond.RerolledFace;Step.Damage", "Window.ModifyAttackDice", "P.13.3")
k("tsj1atargetingcomputer-legendsandrelics", "D", "When.Window;Cond.Attack;Cond.HasToken;Cost.Charge;Cost.DieResult;Step.DiceAdd", "Window.ModifyAttackDice", "P.13.3")
k("tv94", "D", "When.Window;Cond.Side;Cond.Range;Cond.InArc;NEW:Num.AttackDiceCount;Cost.TokenOf;Step.DiceAdd", "Window.ModifyAttackDice", "P.13.3")
k("unhingedastromech-legendsandrelics", "D", "Passive;Hook.DialColor", "", "P.13.4")
k("unstablesublightengines-battleofyavin", "D", "When.Event;Mode.Must;Step.Move;Step.ForEach;Step.Damage", "Ev.ShipDestroyed", "14")
k("ursawren-gunner", "D", "When.Event;Mode.Must;Cond.Range;Num.Count;Step.Gain", "Ev.LockAcquired", "P.13.2")
k("vectoredcannonsrz1", "D", "NEW:Import.ReplaceShipAbility;When.Phase;Step.GrantAction(Kinds Boost,RotateArc;Red)", "Phase.System.During", "14",
  uwaga="wieżyczka i łuk broni: dane karty (turret_front_rear/turret_slots, 12b.4)")
k("veterantailgunner", "D", "When.Event;NEW:Cond.Attack.arc;Step.BonusAttack;NEW:BonusAttack.arc", "Ev.AttackEnd", "P.13.3")
k("veteranturretgunner", "D", "When.Event;Cond.Attack;Step.BonusAttack;NEW:BonusAttack.arc;NEW:Cond.AttackHistory", "Ev.AttackEnd", "P.13.3")
k("virago", "D", "When.Phase;Cost.Charge;Step.GrantAction(Kinds Boost,Red)", "Phase.End.During", "14")
k("virago-title", "D", "When.Phase;Step.GrantAction(Kinds BarrelRoll,Boost;Red)", "Phase.System.During", "14")
k("wartimeloadout", "D", "NEW:Import.ReplaceShipAbility", "", "P.13.3",
  uwaga="sloty = budowa listy; nowa zdolność = shipability-devastatingbarrage")
k("watchfulastromech", "D", "When.Event;Cond.EvAction;Num.Count;Cond.InArc;Step.GrantAction(Kinds Calculate,Red)", "Ev.ActionPerformed", "14",
  uwaga="wyzwalacz Rotate Arc (etap 14); Reload już jest")
k("weaponssystemsofficer", "D", "When.Event;Cond.Attack(Special);Step.Lock", "Ev.AttackEnd", "P.13.3",
  uwaga="wymaganie Lock broni z danych CardAttack")
k("wedgeantilles-legendsandrelics", "D", "Passive;NEW:Passive.Aura;Hook.DefenseDice;NEW:Cond.Attack.arc;Cond.InArc", "", "P.13.4")
k("wingedreversal-legendsandrelics", "D", "When.Event;Cond.Maneuver;Cost.Charge;Step.Gain;NEW:Step.SetManeuver", "Ev.DialRevealed", "14",
  uwaga="maneuver_options w abilities.json już są")
k("xanadublood", "N", uwaga="sama budowa listy (sloty)")
k("xanadublood-title", "D", "When.Event;TargetSpec(arc Bullseye);Step.Gain", "Ev.Decloaked", "14")
k("xg1assaultconfiguration", "D", "Passive;NEW:Hook.AttackWhileDisarmed;NEW:Hook.AttackDiceMax", "", "P.13.4",
  uwaga="limit 3 kości przy rozbrojeniu")

# ---------------------------------------------------------------- other.csv: zdolności statków
k("shipability-fireconvergence", "D", "When.Window;Cond.Side;Cond.InArc(Turret);NEW:Cond.Attack.arc;Cost.Charge;Step.DiceReroll", "Window.ModifyAttackDice", "P.13.3")
k("shipability-heavyweaponturret", "N", uwaga="już w rdzeniu: turret_front_rear i turret_slots z tekstu (12b.4, targeting.rs)")
k("shipability-versatileframe", "D", "Passive;Hook.ActionBarAdd;NEW:Cond.RevealedManeuver", "", "14",
  uwaga="slot = budowa listy; Boost (etap 14)")
k("shipability-intuitivecontrols", "D", "When.Phase;Step.GrantAction(Kinds BarrelRoll,Boost;Purple)", "Phase.System.During", "14")
k("shipability-finetunedcontrols", "D", "When.Event;Cond.Maneuver;Cost.Force;Step.GrantAction(Kinds Boost,BarrelRoll)", "Ev.ManeuverExecuted", "14")
k("shipability-gyrocockpit", "D", "When.Event;Cond.EvToken;Cost.Charge;Step.Gain;NEW:Hook.DropTemplate", "Ev.TokenGained", "14", "W7")
k("shipability-intuitiveinterface", "D", "When.Event;NEW:Cond.ActionSource;Step.GrantAction(Kinds Calculate)", "Ev.ActionPerformed", "P.13.4",
  uwaga="akcja dodana do paska przez ulepszenie slotu Talent/Illicit/Modification")
k("shipability-devastatingbarrage", "D", "When.Window;Mode.Must;Cond.Attack;Cond.InArc;NEW:AttackFlag.CritsUncancellable", "Window.BeforeAttackRoll", "P.13.3",
  uwaga="jeśli NEW < 3 kart: S")
k("shipability-notchedstabilizers", "D", "Passive;NEW:Hook.IgnoreObstacles", "", "13")
k("shipability-tailgun", "S", "NEW:Hook.Dock;Step.Special", "", "14",
  uwaga="S: broń tylna z wartością przedniej broni zadokowanego statku")
k("shipability-autothrusters", "D", "When.Event;Step.GrantAction(Kinds BarrelRoll,Boost;Red)", "Ev.ActionPerformed", "14")
k("shipability-platedhull", "D", "When.Window;Mode.Must;Cond.CritDamaged;Step.DiceChange", "Window.ModifyAttackDice", "P.13.3",
  uwaga="obowiązkowa zmiana kości atakującego przez obrońcę (Must w oknie)")
k("shipability-fullthrottle", "D", "When.Event;Cond.Maneuver;Step.GrantAction(Kinds Evade)", "Ev.ManeuverExecuted", "P.13.2")
k("shipability-commsshuttle", "D", "NEW:Hook.Dock;NEW:Passive.Aura;Hook.ActionBarAdd;When.Window;Step.GrantAction", "Window.BeforeActivate", "14", "W8",
  uwaga="dokowanie (etap 14)")
k("shipability-vectoredcannons", "D", "When.Phase;Step.GrantAction(Kinds Boost,RotateArc;Red)", "Phase.System.During", "14",
  uwaga="ograniczenie wieżyczki już w rdzeniu (12b.4)")
k("shipability-riggedenergycells", "D", "When.Phase;Mode.Must;NEW:Cond.Docked;Step.Lose;Cond.Counter;NEW:Step.Destroy;Step.ForEach;Step.Damage", "Phase.System.During;Phase.Activation.End", "14", "W8",
  uwaga="dokowanie (etap 14)")
k("shipability-bornforthis", "D", "When.Window;Cond.Side;Cond.Range;Cond.HasToken;Step.Choose;Cost.TokenOf;Step.DiceChange;Step.DiceAdd;Step.Gain", "Window.ModifyDefenseDice", "P.13.3",
  uwaga="wydanie skupienia = zmiana wszystkich focus (DiceChange.count jako liczba)")
k("shipability-networkedaim", "D", "Passive;NEW:Hook.NoLockSpend;When.Window;Step.DiceReroll;Num.Count;NEW:Cond.HasLockOn", "Window.ModifyAttackDice", "P.13.4")
k("shipability-networkedcalculations", "D", "When.Window;TargetSpec;Cost.TokenOf;Step.Choose;Step.DiceChange;NEW:Cond.HasCard", "Window.ModifyAttackDice;Window.ModifyDefenseDice", "P.13.3",
  uwaga="wyjątek Independent Calculations przez Cond.HasCard")
k("shipability-pinpointtractorarray", "D", "Passive;NEW:Hook.TurretFacings;When.Event;Cond.Maneuver;Step.Gain;Step.GrantAction(Kinds RotateArc)", "Ev.ManeuverExecuted", "14")
k("shipability-hope", "D", "When.Event;Step.GrantAction(Kinds Focus,Boost)", "Ev.ShipDestroyed", "14")
k("shipability-weaponhardpoint", "N", uwaga="sama budowa listy (slot)")
k("shipability-adaptiveailerons", "D", "When.Window;Mode.Must;Cond.Stressed;Step.Move", "Window.BeforeActivate", "14",
  uwaga="'before you reveal your dial' = przed aktywacją")
k("shipability-microthrusters", "D", "Passive;NEW:Hook.ActionTemplate", "", "14")
k("shipability-refinedgyrostabilizers", "D", "When.Event;Step.GrantAction(Kinds Boost,RotateArc;Red)", "Ev.ActionPerformed", "14",
  uwaga="ograniczenie wieżyczki już w rdzeniu (12b.4)")
k("shipability-concordiafaceoff", "D", "When.Window;Mode.Must;Cond.Attack(range);Cond.InArc;Step.DiceChange;NEW:DiceChange.fromAny", "Window.ModifyDefenseDice", "P.13.3")
k("shipability-imposingbehemoth", "D", "Passive;NEW:Passive.Aura;Hook.DefenseDice;Cond.HasToken;Cond.InArc(FullFront/FullRear)", "", "P.13.4")
k("shipability-pursuitcraft", "D", "When.Event;NEW:Cond.HasCard;NEW:Cond.HasLockOn;Step.Lock", "NEW:Ev.Deployed", "14", "W8",
  uwaga="po wyjściu z doku (etap 14)")
k("shipability-pursuitthrusters", "D", "When.Phase;Step.GrantAction(Kinds Boost)", "Phase.System.During", "14")
k("shipability-deadtorights", "D", "When.Event;Mode.Must;Cond.InArc;NEW:AttackFlag.NoTokenSpend", "Ev.AttackDeclared", "P.13.3")
k("shipability-adaptivesfoils", "D", "When.Event;Mode.Must;Cond.EvAction;Step.Gain;When.Window;Cond.InArc;Step.Remove", "Ev.ActionPerformed;Window.BeforeAttackRoll", "14",
  uwaga="wyzwalacz Barrel Roll (etap 14)")
k("shipability-linkedbattery", "D", "Passive;Hook.AttackDice;Cond.Attack", "", "P.13.4")
k("shipability-controlledailerons", "D", "When.Window;Cond.Stressed;Step.Move", "Window.BeforeActivate", "14")
k("shipability-nimblebomber", "D", "Passive;NEW:Hook.DropTemplate", "", "14", "W7")
k("shipability-chissengineering", "D", "When.Event;Cond.Maneuver;Step.GrantAction(Kinds Lock);When.Window;Cond.Stressed;Cost.Shield;Step.Timed;Hook.RangeBonus", "Ev.ManeuverExecuted;Window.BeforeAttackRoll", "P.13.4")
k("shipability-rotatingcannons", "N", uwaga="już w rdzeniu: turret_front_rear i turret_slots z tekstu (12b.4, targeting.rs)")
k("shipability-explosionwithwings", "D", "When.Setup;Mode.Must;NEW:Step.DealDamageCard;When.Event;Step.Expose;Step.Remove", "Ev.ActionPerformed", "14",
  uwaga="wyzwalacz SLAM (etap 14)")
k("shipability-spacetugtractorarray", "D", "When.Action;TargetSpec(arc Front,range 1);Step.If;Cond.InArc;Step.Gain", "", "P.13.1",
  uwaga="ruch przyciągnięcia samego żetonu tractor należy do zasad żetonu")
k("shipability-twinionengines", "N", uwaga="sama budowa listy (ograniczenie TIE)")
k("shipability-advancedtargetingcomputer", "D", "Passive;Hook.AttackDice;Cond.Attack;Cond.CanPay(LockOn);When.Window;Mode.Must;Step.DiceChange", "Window.ModifyAttackDice", "P.13.4")
k("shipability-sensorblindspot", "D", "Passive;Hook.AttackDice;Hook.RangeBonus;Cond.Attack(range)", "", "P.13.4")
k("shipability-sensorblackout", "D", "Passive;Hook.AttackDice;Hook.DefenseDice;Cond.Attack(range)", "", "P.13.4")
k("shipability-stygiumarray", "D", "When.Event;Step.GrantAction(Kinds Evade);When.Phase;Cost.Token;Step.Gain", "Ev.Decloaked;Phase.End.Start", "14")
k("shipability-finetunedthrusters", "D", "When.Event;Cond.Maneuver;Cond.HasToken;Step.Choose;Step.Gain;Step.GrantAction(Kinds Lock,BarrelRoll)", "Ev.ManeuverExecuted", "14")
k("shipability-lockedandloaded", "D", "NEW:Hook.Dock;NEW:Passive.Aura;When.Event;NEW:Cond.Attack.arc;Step.BonusAttack;NEW:BonusAttack.arc", "Ev.AttackEnd", "14", "W8",
  uwaga="dokowanie (etap 14); zdolność działa na statek-nosiciel")
k("shipability-modularbombingmagazine", "D", "Passive;NEW:Hook.DropTemplate", "", "14", "W7")
k("shipability-coaxiuminjectors", "D", "When.Event;Cond.Maneuver;Cost.Charge;Step.GrantAction(Kinds Slam,Red,even_stressed);Mode.Must;Step.ChooseBy;Step.Expose;Step.Damage", "Ev.ManeuverExecuted;Ev.ActionPerformed", "14")
k("shipability-solo", "D", "When.Window;Num.Count;Cost.Charge;Step.DiceReroll", "Window.ModifyAttackDice;Window.ModifyDefenseDice", "P.13.3")
k("shipability-sensitivecontrols", "D", "When.Phase;Step.GrantAction(Kinds BarrelRoll,Boost;Red)", "Phase.System.During", "14")
k("shipability-modifiedfororganics", "D", "Passive;Hook.DialColor", "", "P.13.4",
  uwaga="Standardized = budowa listy")
k("shipability-lockedsfoils", "D", "When.Event;Mode.Must;Cond.EvAction;Step.Gain", "Ev.ActionPerformed", "14",
  uwaga="wyzwalacz Boost (etap 14)")
k("shipability-copilot", "S", "NEW:Hook.Dock;Step.Special", "", "14",
  uwaga="S: nosiciel ma program pilota zadokowanego statku")
k("shipability-highstakes", "D", "When.Event;NEW:Cond.ActionColor;Step.Roll;Step.If;Cond.Rolled;Step.Remove", "Ev.ActionPerformed", "P.13.2")
k("shipability-formedup", "D", "When.Phase;Num.Count;NEW:Cond.ShipType;Step.Remove", "Phase.End.End", "P.13.1")
k("shipability-prioritizedweaponssystems", "D", "When.Window;Step.Gain;Step.Remove", "Window.BeforeEngage", "P.13.1")
k("shipability-heavyweaponturret-tiesffighter", "D", "When.Event;Step.GrantAction(Kinds RotateArc,White)", "Ev.ActionPerformed", "14",
  uwaga="ograniczenie wieżyczki i Missile już w rdzeniu (12b.4)")
k("shipability-merciless", "D", "When.Window;TargetSpec(from Defender);Step.Gain;Step.DiceReroll;NEW:DiceReroll.faces", "Window.ModifyAttackDice", "P.13.3")
k("shipability-escapecraft", "D", "When.Setup;NEW:Hook.Dock", "", "14", "W8",
  uwaga="start zadokowany; wymóg Hound's Tooth = budowa listy")
k("shipability-leavenoonebehind", "D", "When.Event;Cond.HasToken;Step.Gain;Step.ChooseShips;Step.May;Step.GrantAction(Kinds Boost)", "Ev.ActionPerformed", "14")
k("shipability-adaptativemicrothrusters", "D", "NEW:Hook.ActionTemplate;Cost.Charge", "", "14")
k("shipability-restoredspeedster", "D", "Passive;NEW:Hook.AttackWhileDisarmed;Cond.HasToken", "", "P.13.4")
k("shipability-enduringlimitations", "D", "When.Phase;Mode.Must;Cond.HasToken;Step.Remove;Step.Damage", "Phase.Activation.End", "P.13.2")

# ---------------------------------------------------------------- other.csv: stany, urządzenia, zdalne
# Klucz "dev:<xws>": stany, urządzenia i zdalne mają te same xws co ulepszenia, które je zrzucają.
k("dev:blazerbomb", "D", "Mode.Must;Step.ForEach;Step.Roll;Step.Damage;NEW:Step.PlaceObstacle;NEW:Step.Fuse", "Ev.Detonated;Phase.Activation.End;Phase.End.During", "14", "W7")
k("dev:bomblet", "D", "Mode.Must;Step.ForEach;Step.Roll;Step.Damage", "Ev.Detonated;Phase.Activation.End", "14", "W7")
k("dev:brokentrust", "S", "Step.Special;When.Window;Step.ForEach;Step.Gain;When.Event;Step.Condition", "Window.BeforeAttackRoll;Ev.AttackEnd;Ev.Defended", "P.13.5",
  uwaga="S: strona 'allied' zmienia Friendly/Enemy dla statku ze stanem")
k("dev:buzzdroidswarm", "S", "When.Phase;Step.ForEach;Step.Damage;Step.Special", "Ev.Overlapped", "14",
  uwaga="S: przestawienie zdalnego do prowadnic statku z warunkiem nachodzenia (geometria)")
k("dev:clanwrencommandos", "D", "Mode.Must;Step.Gain;NEW:Step.Relocate;Cost.Charge;Step.DiceChange", "Ev.Overlapped;Phase.Activation.Start;Window.ModifyAttackDice", "14", "W7",
  uwaga="zdalny z bronią; zakaz ataku przy wrogu w zasięgu 0")
k("dev:clustermine", "D", "Mode.Must;Step.Roll;Step.Damage", "Ev.Overlapped;Ev.Detonated", "14", "W7",
  uwaga="zestaw 3 min (geometria rozstawienia w etapie 14)")
k("dev:compromisingintel", "D", "When.Phase;NEW:Cond.HasCard;Cond.Range;NEW:Step.RevealDial;When.Event;NEW:AttackFlag.NoTokenSpend", "Phase.System.During;Ev.AttackDeclared", "P.13.3")
k("dev:concussionbomb", "D", "Mode.Must;Step.ForEach;NEW:Step.DealDamageCard;Step.ChooseBy;Step.Expose;Step.Gain", "Ev.Detonated;Phase.Activation.End", "14", "W7")
k("dev:connernet", "D", "Mode.Must;Step.Damage;Step.Gain", "Ev.Overlapped;Ev.Detonated", "14", "W7")
k("dev:decoyed", "D", "When.Window;TargetSpec;NEW:Cond.HasCard;NEW:ArcSel.AttackArc;Cost.TokenOf;Step.If;NEW:Cond.ShipType;Step.DiceAdd;Step.DiceChange;NEW:DiceChange.fromAny", "Window.ModifyDefenseDice", "P.13.3")
k("dev:drk1probedroid", "D", "When.Phase;NEW:Step.Relocate;NEW:Hook.RangeFrom;Mode.Must;Step.Roll;Step.Damage", "Phase.System.During;Ev.Overlapped", "14", "W7",
  uwaga="statek może stać na zdalnym (znacznik pozycji)")
k("dev:electrochaffcloud", "D", "When.Phase;Mode.Must;NEW:Step.Fuse;NEW:Step.RemoveObstacle", "Phase.End.During", "14", "W7",
  uwaga="urządzenie i przeszkoda")
k("dev:electroprotonbomb", "D", "Mode.Must;Step.ForEach;Step.Roll;Num.Rolled;Step.Lose;Step.Gain;Step.Damage", "Ev.Detonated;Phase.Activation.End", "14", "W7")
k("dev:falsefriend", "D", "When.Phase;NEW:Cond.HasCard;Num.Count;NEW:Step.RevealDial;When.Action;Step.Gain;Step.Condition", "Phase.System.During", "14", "W7",
  uwaga="wrogi zdalny w zasięgu (etap 14)")
k("dev:fearfulprey", "D", "When.Event;Mode.Must;NEW:Cond.HasCard;NEW:Cond.TokenSpentInAttack;Step.Gain", "Ev.Defended", "P.13.3")
k("dev:guarded", "D", "Passive;Hook.DefenseDice;NEW:Passive.valueNum;Num.Count;NEW:Cond.HasCard;NEW:ArcSel.AttackArc;Cond.InArc", "", "P.13.4",
  uwaga="liczba kości z liczby statków (Passive.value to i8)")
k("dev:hunted", "D", "When.Event;Mode.Must;TargetSpec;Step.Condition", "Ev.ShipDestroyed", "P.13.2")
k("dev:illshowyouthedarkside", "S", "Step.Special;Step.Condition", "Ev.DamageSuffered", "P.13.5",
  uwaga="S: przeszukanie talii uszkodzeń i karta leżąca na stanie zamiast krytu")
k("dev:ionbomb", "D", "Mode.Must;Step.ForEach;Step.Gain;Step.Damage", "Ev.Detonated;Phase.Activation.End", "14", "W7")
k("dev:itstheresistance", "S", "When.Setup;Step.Special;Step.Gain;Step.Condition", "Phase.Planning.Start;Ev.ShipDestroyed", "14",
  uwaga="S: statek w rezerwie i rozstawienie w trakcie gry z warunkami geometrii")
k("dev:listeningdevice", "D", "When.Phase;NEW:Cond.HasCard;Cond.Range;NEW:Step.RevealDial", "Phase.System.During", "P.13.2")
k("dev:loosecargo", "N", uwaga="przeszkoda bez zdolności (obsługa przeszkód: etap 13)")
k("dev:markedforelimination", "D", "When.Event;Mode.Must;NEW:Cond.HasCard;NEW:Cond.HasLockOn;NEW:AttackFlag.NoTokenSpend", "Ev.AttackDeclared", "P.13.3")
k("dev:mercilesspursuit", "D", "When.Event;NEW:Cond.HasCard;Step.Lock", "Ev.AttackEnd", "P.13.2")
k("dev:optimizedprototype", "D", "When.Window;NEW:Cond.Attack.arc;NEW:Cond.HasLockOn;NEW:Cond.HasCard;Cost.DieResult;Step.Choose;Step.Lose;Step.Expose", "Window.ModifyAttackDice", "P.13.3")
k("dev:primedforspeed", "D", "Passive;Hook.ActionBarAdd;When.Event;Mode.Must;Cond.EvAction;Step.Damage;Step.Remove", "Ev.ActionPerformed", "14",
  uwaga="SLAM (etap 14)")
k("dev:protonbomb", "D", "Mode.Must;Step.ForEach;Step.Damage", "Ev.Detonated;Phase.Activation.End", "14", "W7")
k("dev:proximitymine", "D", "Mode.Must;Step.Roll;Step.Damage", "Ev.Overlapped;Ev.Detonated", "14", "W7")
k("dev:rattled", "D", "When.Event;Mode.Must;Step.Damage;Step.Condition;When.Action;Num.Count", "Ev.Detonated", "14", "W7",
  uwaga="liczenie bomb/min w zasięgu (obiekty etapu 14)")
k("dev:seismiccharge", "D", "Mode.Must;NEW:Step.RemoveObstacle;Step.ForEach;Step.Damage", "Ev.Detonated;Phase.Activation.End", "14", "W7",
  uwaga="wybór przeszkody jako celu")
k("dev:sensorbuoy", "N", uwaga="zdalny bez zdolności (obsługa zdalnych: etap 14; rozstawia sensorbuoysuite)")
k("dev:sickeningmaneuver", "D", "Passive;NEW:Hook.RedWhileStressed;When.Event;Mode.Must;Cond.Maneuver;Step.Gain;NEW:Step.SetManeuver;Step.Condition", "Ev.DialRevealed;Ev.ManeuverExecuted", "14")
k("dev:spareparts", "N", uwaga="przeszkoda bez zdolności (zrzuca sparepartscanisters; etap 14)")
k("dev:suppressivefire", "D", "Passive;Hook.AttackDice;NEW:Cond.HasCard;When.Event;Mode.Must;Step.Condition;NEW:Cond.AttackHistory", "Ev.Defended;Phase.Engagement.End;Ev.ShipDestroyed", "P.13.4")
k("dev:thermaldetonator", "D", "Mode.Must;Step.ForEach;Step.Roll;Num.Rolled;Step.Gain;Step.Damage", "Ev.Detonated;Phase.Activation.End", "14", "W7")
k("dev:trackingtorpedoes", "D", "When.Phase;NEW:Step.Relocate;Mode.Must;Step.Lock;Step.Roll;Step.Damage", "Ev.Detonated;Ev.ShipDestroyed;Phase.End.During", "14", "W7",
  uwaga="zdalny z namierzeniem i detonacją w łuku")
k("dev:trialsofthedarksaber", "D", "When.Window;Cost.DieResult;NEW:Res.MissionPoint;When.Event;Step.Condition", "Window.ModifyAttackDice;Ev.ShipDestroyed", "15",
  uwaga="punkty misji (etap 15)")
k("dev:youdbettermeanbusiness", "S", "Step.Special;Cost.ChargeOf;Step.BonusAttack;Step.Recover", "Ev.Defended;Phase.Engagement.End", "P.13.5",
  uwaga="S: stan tajny Zam Wesell (SpecialId::ZamWesellSecretCondition, fair.rs)")
k("dev:youshouldthankme", "S", "Step.Special;Step.Recover;Step.Lock;Step.BonusAttack", "Ev.Defended;Phase.Engagement.End", "P.13.5",
  uwaga="S: stan tajny Zam Wesell (SpecialId::ZamWesellSecretCondition, fair.rs)")

# ---------------------------------------------------------------- other.csv: karty uszkodzeń
# Kod rdzenia (rules\damage.rs, P-D14 pkt 1), bez pliku RON. Gotowe: 12b.1 / 12b.5.
DONE = "kod rdzenia rules\\damage.rs (P-D14 pkt 1); rdzeń 12b.5 / P.13.5: zrobione w "
k("damage-panickedpilot", "S", "", "", "-", "-", "S: " + DONE + "12b.1")
k("damage-directhit", "S", "", "", "-", "-", "S: " + DONE + "12b.1")
k("damage-blindedpilot", "S", "", "", "-", "-", "S: " + DONE + "12b.5 (combat, ModDenied::BlindedPilot)")
k("damage-damagedengine", "S", "", "", "-", "-", "S: " + DONE + "12b.5 (dial_difficulty)")
k("damage-weaponsfailure", "S", "", "", "-", "-", "S: " + DONE + "12b.5 (dice_counts)")
k("damage-hullbreach", "S", "", "", "-", "-", "S: " + DONE + "12b.5 (kolejka obrażeń)")
k("damage-structuraldamage", "S", "", "", "-", "-", "S: " + DONE + "12b.5 (dice_counts)")
k("damage-damagedsensorarray", "S", "", "", "-", "-", "S: " + DONE + "12b.5 (actions::validate)")
k("damage-fuelleak", "S", "", "", "-", "-", "S: " + DONE + "12b.5 (kolejka obrażeń)")
k("damage-loosestabilizer", "S", "Step.Damage", "Ev.ManeuverExecuted", "P.13.5", "W8",
  "S: kod rdzenia rules\\damage.rs; rdzeń 12b.5 / P.13.5: 12b.5 robi tylko zakrycie, obrażenie 1 klika właściciel (damage.rs:33) - do dokończenia w P.13.5")
MANUAL = "S: kod rdzenia rules\\damage.rs; rdzeń 12b.5 / P.13.5: ręczna (decyzja 12b-6), automat w P.13.5"
k("damage-woundedpilot", "S", "Step.Roll;Step.Gain", "Ev.ActionPerformed", "P.13.5", "W8", MANUAL)
k("damage-stunnedpilot", "S", "Step.Damage", "Ev.ManeuverExecuted;Ev.Overlapped;Ev.ObstacleHit", "13", "W8",
  MANUAL + " (wymaga przeszkód z etapu 13)")
k("damage-consolefire", "S", "Step.Roll;Step.Damage", "Window.BeforeEngage", "P.13.5", "W8", MANUAL)
k("damage-disabledpowerregulator", "S", "Step.Gain", "Window.BeforeEngage;Ev.ManeuverExecuted", "P.13.5", "W8",
  MANUAL + " (naprawa po manewrze jonowym)")


def key(row):
    return row["xws"]


def main():
    seen = set()
    missing = []
    for name in FILES:
        path = os.path.join(ROOT, "docs", "automation", name)
        with open(path, encoding="utf-8", newline="") as f:
            reader = csv.DictReader(f)
            fields = reader.fieldnames
            rows = list(reader)
        for r in rows:
            if r["same_as"]:
                continue
            x = r["xws"]
            if r["typ"] in ("device", "condition", "remote"):
                x = "dev:" + x
            if x not in C:
                missing.append(f"{name} {x}")
                continue
            entry = C[x]
            seen.add(x)
            klasa, potrzeby, zdarzenia, etap, fala, uwaga = entry
            r["klasa"], r["potrzeby"], r["zdarzenia"] = klasa, potrzeby, zdarzenia
            r["etap_silnika"], r["fala"] = etap, fala
            old = r["uwaga"].split(" ; " + TAG)[0]
            if old.startswith(TAG):
                old = ""
            if uwaga:
                r["uwaga"] = (old + " ; " if old else "") + TAG + uwaga
            else:
                r["uwaga"] = old
            if r["typ"] == "damage":
                r["plik_ron"] = ""
        with open(path, "w", encoding="utf-8", newline="") as f:
            w = csv.DictWriter(f, fieldnames=fields, lineterminator="\n")
            w.writeheader()
            w.writerows(rows)
    if missing:
        sys.exit("brak klasyfikacji: " + ", ".join(missing))
    extra = set(C) - seen
    if extra:
        sys.exit(f"klasyfikacja bez wiersza: {sorted(extra)}")
    print("ok", len(seen))


if __name__ == "__main__":
    main()
