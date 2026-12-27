# Klasyfikacja docs/automation/upgrades-a.csv (PLAN.md P.14.0, krok 2; slownik P-D14).
# Uruchamiac z korzenia repo:  python -I tools/automation/classify_upgrades_a.py
# Wypelnia kolumny klasa, potrzeby, zdarzenia, etap_silnika, fala oraz dopisuje do uwaga " ; P.14.0: ...".
# Ponowne uruchomienie daje ten sam wynik (dopisek P.14.0 w uwaga jest najpierw usuwany).
import csv, os, random, re, sys
from collections import Counter

PATH = os.path.join('docs', 'automation', 'upgrades-a.csv')
COLS = ['xws', 'typ', 'nazwa', 'xwa', 'same_as', 'tekst', 'wstepne', 'klasa', 'potrzeby', 'zdarzenia',
        'etap_silnika', 'fala', 'plik_ron', 'uwaga', 'stan']
FALA = {'P.13.1': 'W1', 'P.13.2': 'W2', 'P.13.3': 'W3', 'P.13.4': 'W4', '13': 'W5', '15': 'W9'}
# Karty, ktore ida w W0: wpis w dzisiejszym abilities.json albo probka/przypadek z P.13.1-P.13.4.
W0 = {
    'overtunedmodulators': 'W0: wpis w abilities.json',
    'captainphasma': 'W0: przypadek P.13.1',
    'hondoohnaka': 'W0: przypadek P.13.2',
    'feedbackarray': 'W0: przypadek P.13.2',
    'darthvader': 'W0: przypadek P.13.2',
    'babufrik': 'W0: przypadek P.13.2',
    'magpulsewarheads': 'W0: przypadek P.13.3',
    'heavylasercannon': 'W0: przypadek P.13.3',
    'advprotontorpedoes': 'W0: tekst przypadku protontorpedoes (P.13.3)',
    'c3po-crew': 'W0: przypadek P.13.4',
    'proudtradition': 'W0: przypadek P.13.4',
    'proudtradition-sideb': 'W0: przypadek P.13.4',
}

WPN = 'bron: wymaganie i koszt w CardAttack (12b.4)'
ONHIT = 'bron: wymaganie/koszt i skutek trafienia (jon/wiazka/zagluszenie) w CardAttack.on_hit (12b.4)'

# xws: (klasa, potrzeby, zdarzenia, etap, fala ('' = z etapu), uwaga)
C = {
'000': ('D', 'When.Phase;Target{Enemy,0-1};ChooseBy(Target0);Gain', 'Phase(Engagement,Start)', 'P.13.1', '', ''),
'4lom': ('D', 'When.Window;Choose(rodzaj zielonego);Gain;AttackFlag;NEW:AttackFlag.DefenderCannotSpend(Token)', 'Window(ModifyAttackDice)', 'P.13.3', '', 'nazwanie rodzaju = Choose po rodzajach'),
'4lom-crew': ('D', 'When.Phase;Cost.Token;Target{Enemy,0-1};Transfer', 'Phase(End,Start)', 'P.13.1', '', ''),
'aaylasecura': ('D', 'When.Window;Cond.InArc(Bullseye);Cond.Side;Cond.Range;DiceChange', 'Window(ModifyDefenseDice)', 'P.13.3', '', 'zmienia kosci przyjaznego obroncy'),
'aceinthehole-battleoverendor': ('D', 'When.Phase;Cost.Charge;Gain;GrantAction(BarrelRoll)', 'Phase(Engagement,Start)', '14', 'W6', 'beczka = GrantAction z ruchem (etap 14)'),
'admiralsloane': ('D', 'Mode.Must;Cond.Destroyed;Gain(Attacker);DiceReroll;Cond.Stressed', 'Event(Defended);Window(ModifyAttackDice)', 'P.13.3', '', ''),
'advancedsensors': ('D', 'When.Event;GrantAction;Timed;NEW:Hook.NoMoreActions', 'Event(DialRevealed)', 'P.13.4', '', ''),
'advprotontorpedoes': ('D', 'When.Window;Cond.Attack(ThisCard);DiceChange', 'Window(ModifyAttackDice)', 'P.13.3', '', WPN),
'agentkallus': ('D', 'When.Setup;Target{Enemy};Condition(Assign);DiceChange;NEW:Cond.HasCondition', 'Setup;Window(ModifyAttackDice)', 'P.13.3', '', ''),
'agentterex': ('D', 'When.Setup;CardToken(Place);Target{Friendly,0-3};Cost.CardToken;Gain;If;Cond.CardTokens;Flip', 'Setup;Phase(Engagement,Start)', 'P.13.2', '', ''),
'agentterex-sideb': ('D', 'Mode.Must;Roll;Cond.Rolled;If;Gain;When.Action;Target{Any,0-3};Choose;Transfer', 'Phase(System,Start)', 'P.13.2', '', ''),
'ahsokatano-crew': ('D', 'When.Event;Cond.Maneuver(full);Cost.Force;Target{Friendly,FullRear,1-2};GrantAction(Focus,Red,even_stressed)', 'Event(ManeuverExecuted)', 'P.13.2', '', ''),
'ahsokatano-legendsandrelics': ('D', 'When.Window;Cost.Force;Timed;Hook.IgnoreObstacles(etap13);Lock(Acquire);Target{Enemy,Front,1}', 'Window(BeforeActivate);Ev.ObstacleHit(etap13)', '13', '', ''),
'amilynholdo': ('D', 'When.Window;Target{Friendly,other,1-2};Choose(po rodzajach);If;Cond.HasToken;Transfer', 'Window(BeforeEngage)', 'P.13.1', '', 'rodzaj, ktorego cel nie ma = Choose po rodzajach z If(Not HasToken)'),
'ancillaryionweapons-siegeofcoruscant': ('D', 'When.Window;Cond.Attack(Primary);NEW:Cond.AttackArc;Cost.Charge;NEW:AttackFlag.CritsAsIon', 'Window(BeforeAttackRoll)', 'P.13.3', '', ''),
'apexpredator-battleoverendor': ('D', 'When.Window;Cond.Attack(Primary);Cond.Initiative;NEW:Num.Initiative;DiceReroll', 'Window(ModifyAttackDice)', 'P.13.3', '', ''),
'attackspeed-battleofyavin': ('D', 'When.Event;Cond.Maneuver;Move(boost, nie akcja)', 'Event(ManeuverExecuted)', '14', 'W6', ''),
'autoblasters': ('D', 'Passive;Hook.AttackDice;Cond.Attack(ThisCard);Cond.InArc(Bullseye);NEW:AttackFlag.EvadesNoCancelCrits;NEW:Cond.AttackArc', 'Hook(AttackDice);Event(AttackDeclared)', 'P.13.4', '', WPN + '; czesc o neutralizacji = Must przy AttackDeclared z flaga'),
'babufrik': ('D', 'When.Event;Cond.EvToken;Cost.Charge;ReplaceEvent;CardToken;Mode.Must;If;Cond.CanPay', 'Event(TokenGained);Phase(System,During)', 'P.13.2', '', ''),
'backwardstailslide': ('D', 'Passive;Hook.MoveThroughObstacles(etap14);NEW:Cond.OtherCardSide(Configuration);Mode.Must;Gain', 'Ev.ObstacleHit(etap13)', '14', 'W6', ''),
'barragerockets': ('D', 'When.Window;Cond.Attack(ThisCard);Cond.InArc(Bullseye);ChooseNumber;Lose;DiceReroll(max Num)', 'Window(ModifyAttackDice)', 'P.13.3', '', WPN),
'bazemalbus': ('S', 'Special;NEW:Cond.EvAction;Num.Count;Num.Min', 'Event(ActionPerformed)', 'P.13.5', '', 'S: zmiana koloru wykonywanej akcji (treat as red), P-D14 pkt 8'),
'blanksignature-battleoverendor': ('D', 'When.Window;NEW:Cond.LockOn;Cost.Charge;DiceChange', 'Window(ModifyDefenseDice)', 'P.13.3', '', ''),
'blindspottargeter-legendsandrelics': ('D', 'When.Window;Cond.Attack(Primary);Cond.InArc(Firing);DiceChange', 'Window(ModifyAttackDice)', 'P.13.3', '', ''),
'bobafett': ('S', 'Special;When.Setup', 'Setup', '13', 'W8', 'S: start w rezerwie i rozstawienie z warunkiem geometrii (przeszkoda, zasieg od wrogow)'),
'bokatankryze-rebel-scum': ('D', 'When.Event;Cond.Destroyed(Defender);ForEach{Friendly,0-2};May;Remove', 'Event(AttackEnd)', 'P.13.1', '', ''),
'burstlaserturret-legendsandrelics': ('D', 'When.Window;Cond.Attack(ThisCard);Cost.Charge;AttackDiceMod', 'Window(BeforeAttackRoll)', 'P.13.3', '', WPN + '; limit "max 3" = PerMoment przy 2 kosciach broni'),
'c3po': ('D', 'NEW:Window.BeforeDefenseRoll;Cost.Token;ChooseNumber;Later;NEW:Cond.RolledEqNum;DiceAdd;Mode.Must;NEW:Cond.EvAction;Gain', 'Window(ModifyDefenseDice);Event(ActionPerformed)', 'P.13.3', '', ''),
'c3po-crew': ('D', 'Passive;Hook.CoordinateRange;Mode.Must;NEW:Cond.EvAction;Gain', 'Hook(CoordinateRange);Event(ActionPerformed)', 'P.13.4', '', ''),
'c3po-republic': ('D', 'When.Window;Cond.HasToken;DiceReroll;Mode.Must;NEW:Cond.EvAction;Gain', 'Window(ModifyDefenseDice);Event(ActionPerformed)', 'P.13.3', '', ''),
'cadbane': ('D', 'When.Event;GrantAction(Boost,Red)', 'Ev.DeviceDropped(etap14)', '14', 'W7', ''),
'captainhark': ('D', 'When.Event;Cond.Maneuver(Red,full);Cond.HasToken;Cost.Charge;Gain', 'Event(ManeuverExecuted)', 'P.13.1', '', ''),
'captainphasma': ('D', 'Mode.Must;ForEach{Enemy,0-1,Not Stressed};Gain', 'Phase(Engagement,End)', 'P.13.1', '', ''),
'captive-legendsandrelics': ('D', 'When.Event;Cond.Is(Defender,This);Cost.Charge;Gain(Attacker)', 'Event(AttackDeclared)', 'P.13.3', '', ''),
'cassianandor': ('S', 'Special;When.Phase;Target{Enemy,1-2};NEW:Step.SetDial', 'Phase(System,During)', 'P.13.5', 'W8', 'S: podglad tarczy przeciwnika (informacja ukryta, commit tarcz) i zmiana wlasnej tarczy'),
'chancellorpalpatine': ('D', 'When.Event;Cond.Range(Attacker);Cost.Force;Gain(Attacker);When.Phase;Flip', 'Event(Defended);Phase(End,During)', 'P.13.1', '', ''),
'chancellorpalpatine-sideb': ('D', 'Mode.Must;NEW:Cond.EvAction(Coordinate,Purple);Gain(EvOther);Choose;Recover', 'Event(Coordinated)', 'P.13.2', '', ''),
'chewbacca': ('D', 'When.Phase;Cost.Charge;Repair', 'Phase(Engagement,Start)', 'P.13.2', '', ''),
'chewbacca-battleofyavin': ('D', 'When.Event;NEW:Cond.EvAction;Gain', 'Event(ActionPerformed)', 'P.13.1', '', ''),
'chewbacca-crew': ('D', 'When.Phase;Cost.Token;Repair', 'Phase(End,Start)', 'P.13.2', '', ''),
'chewbacca-crew-swz19': ('D', 'When.Setup;Lose;Mode.Must;Recover;When.Window;Cost.Charge;DiceChange', 'Setup;Event(DamageCardDealt);Window(ModifyAttackDice)', 'P.13.3', '', ''),
'chopper-crew': ('D', 'When.Event;GrantAction(even_stressed);Mode.Must;Cond.Stressed;ChooseBy(This);Expose;Damage', 'Event(ManeuverExecuted);Event(ActionPerformed)', 'P.13.2', '', 'Perform Action step = po wykonaniu manewru'),
'cienaree': ('D', 'When.Event;NEW:Cond.EvAction;Gain;Rotate', 'Event(Coordinated)', '14', 'W6', ''),
'cikatrovizago': ('S', 'Special', 'Phase(End,During)', '15', 'W8', 'S: wymiana kart ulepszen miedzy statkami i zwrot na koniec gry'),
'clantraining': ('D', 'When.Window;NEW:Cond.Cmp(Num,Num);Num.Count;Cond.HasToken;Cost.Charge;GrantAction(Focus,Red);Mode.Must;Recover', 'Window(BeforeEngage);Event(AttackEnd)', 'P.13.2', '', ''),
'clanwrencommandos': ('D', 'When.Phase;Cost.Charge;Drop(remote);extras(Remote)', 'Phase(System,During)', '14', 'W7', 'program zdalnego w devices.ron'),
'cloakingdevice': ('D', 'When.Action;Cost.Charge;Perform(Cloak);Mode.Must;Roll;If;Cond.Rolled', 'Phase(Planning,Start);Ev.Decloaked(etap14)', '14', 'W6', 'maskowanie i odslona = etap 14'),
'clustermissiles': ('D', 'When.Event;Cond.Attack(ThisCard);Target{Any,other,0-1 from Defender};BonusAttack;NEW:BonusAttack.IgnoreReqCost', 'Event(AttackEnd)', 'P.13.3', '', WPN),
'coaxiumhyperfuel': ('D', 'Passive;Hook.ActWhileStressed(SLAM);Mode.Must;ChooseBy(This);Expose;Damage;When.Event;NEW:Cond.ManeuverPartial;GrantAction(SLAM)', 'Event(ActionPerformed);Event(ManeuverExecuted)', '14', 'W6', ''),
'collected-battleoverendor': ('D', 'When.Event;Cond.Attack(Primary);Cost.Token;Gain', 'Event(AttackEnd)', 'P.13.3', '', ''),
'collisiondetector': ('D', 'Passive;Hook.MoveThroughObstacles(etap14);When.Event;Cost.Charge;Timed;Hook.IgnoreObstacleEffects(etap13)', 'Ev.Overlapped(etap13);Ev.ObstacleHit(etap13)', '14', 'W6', ''),
'commandermalarus': ('D', 'When.Window;Cond.Side;NEW:Cond.Limited;Cond.Attack(Primary);NEW:DiceReroll.Face;Later;Flip', 'Window(ModifyAttackDice);Event(AttackMissed)', 'P.13.3', '', ''),
'commandermalarus-sideb': ('D', 'Mode.Must;Cond.InArc(Bullseye);DiceChange(all);Gain;If;Damage', 'Window(ModifyAttackDice)', 'P.13.3', '', 'obrazenie z karty po ataku (ograniczenie 12b)'),
'commanderpyre': ('D', 'When.Setup;Mode.Must;Target{Enemy};Gain;When.Window;Cond.Stressed(Attacker);DiceReroll', 'Setup;Window(ModifyDefenseDice)', 'P.13.3', '', ''),
'composure': ('D', 'When.Event;Cond.HasToken(zielone,0);GrantAction(Focus);Timed;NEW:Hook.NoMoreActions', 'NEW:Ev.ActionFailed', 'P.13.4', '', ''),
'concussionmissiles': ('D', 'Mode.Must;Cond.Attack(ThisCard);ForEach{Any,0-1 from Defender};Expose', 'Event(AttackHit)', 'P.13.3', '', WPN),
'contrabandcybernetics': ('D', 'When.Window;Cost.Charge;Timed;Hook.ActWhileStressed;NEW:Hook.RedManeuverWhileStressed', 'Window(BeforeActivate)', 'P.13.4', '', 'ladunek bez odnowy = dane karty'),
'corsaircrew': ('D', 'When.Window;Cond.Size(Defender);Cost.DieResult;Gain(Defender)', 'Window(ModifyAttackDice)', 'P.13.3', '', ''),
'crackshot': ('D', 'NEW:Window.BeforeNeutralize;Cond.Attack(Primary);Cond.InArc(Bullseye);Cost.Charge;DiceCancel', 'NEW:Window.BeforeNeutralize', 'P.13.3', '', ''),
'crimelord-talent': ('D', 'When.Event;Cond.InArc(Front);Cost.Charge;Gain(Attacker)', 'Event(Defended)', 'P.13.1', '', ''),
'cutthroat': ('D', 'When.Event;NEW:Cond.Limited;NEW:Cond.HasUpgrade;Choose;Remove;ChooseCard;Recover(ChargeOf)', 'Event(ShipDestroyed)', 'P.13.2', '', ''),
'daredevil': ('D', 'Passive;NEW:Hook.MoveVariant(Boost,1-turn,Red)', 'etap 14: wariant akcji z ruchem', '14', 'W6', 'treat as red przy wyborze szablonu = wariant akcji etapu 14, nie zmiana koloru po fakcie'),
'darthvader': ('D', 'When.Phase;Target{Any,Firing,0-2};Cost.Force;ChooseBy(Target0);Cost.Token;Damage', 'Phase(Engagement,Start)', 'P.13.2', '', ''),
'deadeyeshot': ('D', 'When.Window;Cond.Attack(Primary);Cond.InArc(Bullseye);Choose;Cost.DieResult;DiceChange;Expose(Defender)', 'Window(ModifyAttackDice)', 'P.13.3', '', ''),
'deadmansswitch': ('D', 'Mode.Must;ForEach{Any,other,0-1};Damage', 'Event(ShipDestroyed)', 'P.13.2', '', ''),
'deathtroopers': ('D', 'Passive;NEW:Hook.CannotRemoveToken;NEW:Passive.Aura(ShipSet)', 'Hook(nowy)', 'P.13.4', '', 'regula bierna dzialajaca na wrogie statki w zasiegu (aura)'),
'deathwatchcommandos': ('D', 'When.Phase;Cost.Charge;Drop(remote);extras(Remote)', 'Phase(System,During)', '14', 'W7', 'program zdalnego w devices.ron'),
'debrisgambit': ('D', 'Passive;Hook.ActionColor(Evade,White);NEW:Cond.ObstacleInRange(etap13)', 'Hook(ActionColor)', '13', '', ''),
'dedicated': ('D', 'When.Window;Cond.Side;Cond.InArc(Left/Right);Cond.Range;NEW:Cond.Limited;NEW:Cond.HasUpgrade;Cond.HasToken;Gain;NEW:DiceReroll.Face;NEW:DiceReroll.OtherShip', 'Window(ModifyDefenseDice)', 'P.13.3', '', ''),
'determination-talent': ('D', 'When.Window;Cond.Attack(Primary);Cond.InArc(Bullseye);Damage;DiceAdd', 'Window(ModifyAttackDice)', 'P.13.3', '', 'obrazenie z karty po ataku (ograniczenie 12b)'),
'diamondboronmissiles': ('D', 'When.Event;Cond.Attack(ThisCard);Cost.Charge;ForEach{Any,0-1 from Defender};NEW:Cond.Agility;Roll;Num.Rolled;Damage', 'Event(AttackHit)', 'P.13.3', '', WPN),
'directorkrennic': ('D', 'When.Setup;Mode.Must;Target{Friendly,other};Condition(Assign)', 'Setup', 'P.13.2', '', ''),
'disciplined': ('D', 'When.Event;NEW:Cond.Limited;NEW:Cond.HasUpgrade;GrantAction(Lock,BarrelRoll)', 'Event(ShipDestroyed)', '14', 'W6', 'beczka = GrantAction z ruchem'),
'discordmissiles': ('D', 'When.Phase;Cost.Token;Cost.Charge;Launch(remote);extras(Remote)', 'Phase(Engagement,Start)', '14', 'W7', ''),
'dorsalturret': ('N', '', '', '-', '-', 'N: sama bron (CardAttack 12b.4), akcja obrotu z grants'),
'efficientprocessing-swz103': ('D', 'Mode.Must;NEW:Cond.EvAction;Gain', 'Event(ActionPerformed)', 'P.13.1', '', ''),
'electrochaffmissiles': ('D', 'When.Phase;Cost.Charge;Launch(electro-chaff);extras(Device)', 'Phase(System,During)', '14', 'W7', ''),
'elusive': ('D', 'When.Window;Cost.Charge;DiceReroll;Mode.Must;Cond.Maneuver(Red,full);Recover', 'Window(ModifyDefenseDice);Event(ManeuverExecuted)', 'P.13.3', '', ''),
'embo-crew': ('D', 'When.Phase;NEW:Cond.Cmp(Num,Num);Num.Count;GrantAction(Reinforce,Red)', 'Phase(Engagement,Start)', 'P.13.2', '', ''),
'emperorpalpatine': ('D', 'When.Window;Cond.Side;Cost.Force;DiceChange', 'Window(ModifyAttackDice);Window(ModifyDefenseDice)', 'P.13.3', '', 'dwie zdolnosci: atak i obrona (jak wydanie Mocy)'),
'enduring': ('D', 'Passive;NEW:AttackFlag.CritsNeutralizedFirst;Cond.InArc;When.Event;NEW:Cond.EvDamage(Crit);GrantAction(Calculate|Focus,Red,even_stressed)', 'Event(AttackDeclared);Event(DamageSuffered)', 'P.13.3', '', ''),
'energyshellcharges': ('D', 'When.Window;Cond.Attack(ThisCard);Cost.Token;DiceChange;When.Action;Recover', 'Window(ModifyAttackDice)', 'P.13.3', '', WPN + '; Reload tej karty = Action z Recover'),
'ensnare': ('D', 'When.Phase;Cond.HasToken;Target{Any,SingleTurret,0-1};Transfer', 'Phase(Activation,End)', 'P.13.1', '', ''),
'escortfighter-talent': ('D', 'When.Window;Cond.Side;Cond.Size;Cond.InArc(Firing);Cost.Charge;Gain;DiceAdd', 'Window(ModifyDefenseDice)', 'P.13.3', '', ''),
'experthandling': ('N', '', '', '-', '-', 'N: w danych tylko tekst fabularny; zdolnosc = biala beczka z grants/restrictions (pasek akcji z danych)'),
'falsetranspondercodes': ('D', 'Mode.Must;Cond.Counter(Charge);Lose;Perform(Jam,ignore_range)', 'Event(LockAcquired)', 'P.13.2', '', 'dwa wpisy: namierzenie przeze mnie i na mnie'),
'fanatic-battleofyavin': ('D', 'When.Window;Cond.Attack(Primary);Cond.Damaged;DiceChange', 'Window(ModifyAttackDice)', 'P.13.3', '', ''),
'fanatical': ('D', 'When.Window;Cond.Attack(Primary);Cond.Counter(Shield);DiceChange', 'Window(ModifyAttackDice)', 'P.13.3', '', ''),
'fearless': ('D', 'When.Window;Cond.Attack(Primary,range 1);NEW:Cond.AttackArc;Cond.InArc(Front);DiceChange', 'Window(ModifyAttackDice)', 'P.13.3', '', ''),
'feedbackarray': ('D', 'When.Window;Gain;ForEach{Any,other,0-0};Damage', 'Window(BeforeEngage)', 'P.13.2', '', ''),
'feedbackemitter-battleoverendor': ('D', 'When.Event;Cost.Charge;Perform(Jam,ignore_range)', 'Event(LockAcquired)', 'P.13.2', '', ''),
'feedbackping': ('D', 'When.Event;NEW:Cond.DeviceInRange(etap14);Lock(Acquire,ignore_range)', 'Event(ManeuverExecuted)', '14', 'W7', ''),
'fennecshand-legendsandrelics': ('D', 'When.Event;Cond.Maneuver(full);NEW:Cond.EvAction;Cost.Charge;Target{Enemy,Bullseye};Gain;May;Lock(Acquire)', 'Event(ManeuverExecuted);Event(ActionPerformed)', 'P.13.2', '', 'dwa wyzwalacze = dwie zdolnosci'),
'fennrau': ('D', 'When.Window;NEW:ShipRef.Active;NEW:Cond.RevealedManeuver;NEW:Cond.Cmp(Num,Num);Num.Count;Remove', 'Window(BeforeEngage)', 'P.13.1', '', 'okno BeforeEngage innego statku'),
'firecontrolsystem': ('D', 'When.Window;NEW:Cond.LockOn;DiceReroll;NEW:AttackFlag.NoSpendLock', 'Window(ModifyAttackDice)', 'P.13.3', '', ''),
'fives': ('D', 'Mode.Must;Cond.Initiative;NEW:Num.Initiative;Choose;CardToken(Place);When.Window;Cost.CardToken;Gain', 'Event(AttackMissed);Window(BeforeEngage)', 'P.13.3', '', ''),
'flechettecannons-cannon': ('D', 'Mode.Must;Cond.Attack(ThisCard);Cond.InArc(Bullseye);Gain(Defender)', 'Event(AttackHit)', 'P.13.3', '', 'bron bez kosztu (CardAttack 12b.4)'),
'forthecause-talent': ('D', 'When.Window;Cost.DieResult;Target{Friendly,1-2};Choose;Remove', 'Window(ModifyAttackDice);Window(ModifyDefenseDice)', 'P.13.3', '', ''),
'freelanceslicer': ('D', 'When.Window;Cost.LockOn(Attacker);Roll;Gain(Attacker);If;Cond.Rolled', 'Window(BeforeAttackRoll)', 'P.13.3', '', 'obronca w oknie BeforeAttackRoll'),
'ga97': ('D', 'When.Setup;Choose(koszt Charge 3/4/5);Target{Friendly,other};Condition(Assign)', 'Setup', 'P.13.2', '', ''),
'gamutkey': ('D', 'When.Phase;Cost.Charge;Target{Any,0-1};Timed;NEW:Hook.KeepTokens', 'Phase(End,Start)', 'P.13.4', '', ''),
'garsaxon': ('D', 'When.Window;Cond.Side;Cond.Range;Cond.Initiative;NEW:Cond.LockOn;DiceChange', 'Window(ModifyAttackDice)', 'P.13.3', '', ''),
'generalgrievous': ('D', 'NEW:Window.AfterNeutralize;NEW:Cond.Cmp(Num,Num);Num.Rolled;Cost.Charge;DiceCancel;Mode.Must;Recover', 'NEW:Window.AfterNeutralize;Event(ShipDestroyed)', 'P.13.3', '', ''),
'generalhux': ('S', 'Special', 'Event(ActionPerformed)', 'P.13.5', '', 'S: zmiana koloru trwajacej koordynacji i koordynacja wielu statkow ta sama akcja'),
'generalhux-crew': ('S', 'Special', 'Event(ActionPerformed)', 'P.13.5', '', 'S: jak generalhux (filtr typu statku)'),
'ghostcompany': ('D', 'When.Event;Cond.Attack(Primary);Cond.HasToken;BonusAttack(Turret);NEW:Cond.AttackedThisRound', 'Event(AttackEnd)', 'P.13.3', '', ''),
'gnkgonkdroid': ('D', 'When.Setup;Lose;When.Action;Recover;Cost.Charge', 'Setup', 'P.13.2', '', ''),
'grandinquisitor': ('D', 'When.Event;Cost.Force;GrantAction(OnBarOf This,color Red);NEW:ActionFilter.Color(White)', 'Event(DialRevealed)', 'P.13.2', '', ''),
'grandmofftarkin': ('D', 'When.Phase;Cost.Charge;ForEach{Friendly};May;ChooseShips;NEW:Cond.LockOn;Lock(Acquire)', 'Phase(System,During)', 'P.13.2', '', ''),
'graviticdeflection': ('D', 'When.Window;DiceReroll(max Num);Num.Count;Cond.HasToken(Tractor);Cond.InArc(Firing of Attacker)', 'Window(ModifyDefenseDice)', 'P.13.3', '', ''),
'greefkarga': ('D', 'NEW:Side.Allied;When.Event;NEW:Cond.LockOn;Lock(Acquire)', 'Event(Coordinated)', 'P.13.2', '', 'czesc "allied" ma skutek tylko z In It For The Money'),
'hansolo-crew': ('D', 'Mode.Must;NEW:Cond.EvAction;Gain;Num.Count', 'Event(ActionPerformed)', 'P.13.1', '', ''),
'heavylasercannon': ('D', 'Mode.Must;Cond.Attack(ThisCard);DiceChange(all)', 'Window(ModifyDefenseDice)', 'P.13.3', '', 'bron bez kosztu (CardAttack); "po kroku modyfikacji ataku" = Must na poczatku okna obrony'),
'heavyplasmamissiles-alphaclassstarwing': ('D', 'Mode.Must;Cond.Attack(ThisCard);Lose(Defender,Shield)', 'Event(AttackHit)', 'P.13.3', '', WPN),
'herasyndulla': ('D', 'Passive;NEW:Hook.RedManeuverWhileStressed;Mode.Must;Cond.Maneuver(Red,full);Cond.HasToken;Remove;Damage', 'Event(ManeuverExecuted)', 'P.13.4', '', ''),
'heroic': ('D', 'When.Window;NEW:Num.DiceCount;Cond.Rolled;DiceReroll', 'Window(ModifyAttackDice);Window(ModifyDefenseDice)', 'P.13.3', '', ''),
'heroicsacrifice-battleoverendor': ('D', 'Passive;Hook.ActWhileStressed(SLAM);Mode.Must;Roll;ForEach{Any,0-0,Size};Damage;NEW:Damage.BypassShields;NEW:Step.DestroySelf', 'Event(ActionPerformed)', '14', 'W6', ''),
'homingbeacon-sensor': ('D', 'NEW:Window.DuringAction(Lock);Cost.Charge;Timed;Hook.LockRange;When.Event;Cond.Maneuver(advanced);Target{Enemy,Front,1-2};Lock(Acquire)', 'NEW:Window.DuringAction;Event(ManeuverExecuted)', 'P.13.4', '', ''),
'homingmissiles': ('D', 'Mode.Must;Cond.Attack(ThisCard);ChooseBy(Defender);Damage;NEW:AttackFlag.SkipDiceAsHit', 'Event(AttackDeclared)', 'P.13.3', '', WPN),
'homingtorpedoes': ('D', 'Mode.Must;Cond.Attack(ThisCard);ChooseBy(Defender);Damage;NEW:AttackFlag.SkipDiceAsHit', 'Event(AttackDeclared)', 'P.13.3', '', WPN),
'hondoohnaka': ('D', 'When.Action;Target x2{Any,1-3};Cond.SameSide;Perform(Coordinate);Perform(Jam,ignore_range)', '', 'P.13.2', '', ''),
'hopeful': ('D', 'When.Event;NEW:Cond.Limited;NEW:Cond.HasUpgrade;GrantAction(Focus,Boost)', 'Event(ShipDestroyed)', '14', 'W6', 'boost = GrantAction z ruchem'),
'hotshottailblaster': ('N', '', '', '-', '-', 'N: bron z kosztem (CardAttack 12b.4); zasieg 0 = minrange 0 w danych broni (sprawdzic, ze declare go przyjmuje)'),
'ig11': ('S', 'Special;When.Setup;CardToken;Gain;Flip', 'Event(DamageCardDealt)', 'P.13.5', '', 'S: zastapienie karty uszkodzen ("before you would be dealt", ReplaceEvent tylko dla TokenGained)'),
'ig11-sideb': ('D', 'Mode.Must;CardToken(Take);If;Cond.CardTokens;NEW:Step.DestroySelf;ForEach{Any,other,0-1};Damage;When.Action;CardToken(Place)', 'Phase(End,During)', 'P.13.2', '', ''),
'ig88d': ('S', 'Special;Mode.Must;NEW:Cond.EvAction;Gain', 'Event(ActionPerformed)', 'P.13.5', '', 'S: przejecie zdolnosci pilota innych statkow (kopiowanie programow)'),
'imperialsupercommandos': ('D', 'When.Phase;Cost.Charge;Drop(remote);extras(Remote)', 'Phase(System,During)', '14', 'W7', ''),
'inertialdampeners': ('D', 'When.Event;Cost.Shield;NEW:Step.SetManeuver;Gain', 'Event(DialRevealed)', '14', 'W6', ''),
'informant': ('D', 'When.Setup;Mode.Must;Target{Enemy};Condition(Assign)', 'Setup', 'P.13.2', '', ''),
'initforthemoney': ('S', 'Special;NEW:Side.Allied;NEW:Cond.Limited;Gain;Flip', 'Event(ShipDestroyed)', 'P.13.5', '', 'S: pojecie "allied" i zmiana strony statkow (strona B); dolaczenie do innych frakcji = budowa listy'),
'interloperturn': ('D', 'When.Event;NEW:Cond.ObstacleInRange(etap13);Cond.Maneuver;Gain', 'Event(DialRevealed)', '13', '', 'przed wykonaniem manewru = po ujawnieniu tarczy'),
'intimidation': ('D', 'Mode.Must;Cond.Side(Defender);Cond.Range;DefenseDiceMod', 'Event(AttackDeclared)', 'P.13.3', '', ''),
'ioncannon': ('N', '', '', '-', '-', 'N: ' + ONHIT),
'ionlimiteroverride': ('D', 'When.Event;Cond.Maneuver(Red,full);GrantAction(BarrelRoll,even_stressed);Roll;If;Gain', 'Event(ManeuverExecuted)', '14', 'W6', ''),
'ionmissiles': ('N', '', '', '-', '-', 'N: ' + ONHIT),
'isbslicer': ('D', 'Passive;NEW:Hook.CannotRemoveToken;NEW:Passive.Aura(ShipSet)', 'Hook(nowy)', 'P.13.4', '', ''),
'itsatrap-battleoverendor': ('D', 'When.Window;NEW:Cond.Cmp(Num,Num);Num.Count;NEW:DiceReroll.Face', 'Window(ModifyDefenseDice)', 'P.13.3', '', ''),
'jabbathehutt': ('D', 'When.Phase;Target{Friendly,0-2};Cost.Charge;ChooseCard;Recover(ChargeOf)', 'Phase(End,During)', 'P.13.1', '', ''),
'jammingbeam': ('N', '', '', '-', '-', 'N: ' + ONHIT),
'jangofett': ('D', 'When.Window;Cost.LockOn;DiceChange(kosci przeciwnika)', 'Window(ModifyAttackDice);Window(ModifyDefenseDice)', 'P.13.3', '', ''),
'juke': ('D', 'When.Window;Cond.HasToken;DiceChange(kosci obroncy)', 'Window(ModifyDefenseDice)', 'P.13.3', '', ''),
'jynerso': ('D', 'When.Event;Cond.EvToken;ReplaceEvent;Gain(Ev)', 'Event(TokenGained)', 'P.13.2', '', ''),
'k2so': ('D', 'When.Phase;Target{Friendly,0-3};Gain', 'Phase(System,During)', 'P.13.1', '', ''),
'kananjarrus': ('D', 'When.Event;Cond.Maneuver(White,full);Cost.Force;Remove(Ev)', 'Event(ManeuverExecuted)', 'P.13.1', '', ''),
'kaydelconnix': ('D', 'When.Event;NEW:Step.SetDial;Timed;Hook.DialColor', 'Event(DialRevealed)', '14', 'W6', 'dzis not_ported w abilities.json (Other maneuver)'),
'ketsuonyo': ('D', 'When.Phase;Target{Enemy,Firing,0-2};Timed;NEW:Hook.KeepTokens', 'Phase(End,Start)', 'P.13.4', '', ''),
'kinesoswitch-illicit': ('D', 'When.Event;NEW:Cond.EvAction(SLAM);Cond.Maneuver(full);Cost.Charge;Lock(Break)', 'Event(ActionPerformed)', '14', 'W6', 'SLAM istnieje od etapu 14'),
'kitfisto': ('D', 'When.Phase;Target{Friendly,0-1};Cost.Force;GrantAction(Evade,Red)', 'Phase(Engagement,Start)', 'P.13.2', '', ''),
'korkiekryze': ('D', 'When.Event;Transfer(zielony);Mode.Must;NEW:Cond.ObstructedBy(etap13);DefenseDiceMod', 'Event(AttackDeclared)', '13', '', ''),
'korrsella': ('D', 'Mode.Must;Cond.Maneuver(Blue,full);Remove(Num.Tokens)', 'Event(ManeuverExecuted)', 'P.13.1', '', ''),
'kuiil': ('D', 'When.Action;Roll;NEW:Num.DamageCards;Num.Rolled;NEW:Repair.Count;Remove;Gain', '', 'P.13.2', '', ''),
'kyloren': ('D', 'When.Action;Target{Enemy,1-3};Cost.Force;Condition(Assign)', '', 'P.13.2', '', ''),
'l337': ('D', 'When.Window;Flip;NEW:Step.ForceReroll', 'Window(ModifyAttackDice)', 'P.13.3', '', 'strona B = same_as pilot:l337'),
'l337-crew': ('D', 'When.Window;Cost.Charge;NEW:Step.ForceReroll;Passive;Hook.DialColor;Cond.Counter(Charge)', 'Window(ModifyAttackDice);Hook(DialColor)', 'P.13.4', '', ''),
'landocalrissian': ('D', 'When.Action;Roll;Num.Rolled;Gain;If;Cond.Rolled;ChooseBy;NEW:ChooseBy.Opponent', '', 'P.13.2', '', ''),
'landocalrissian-crew': ('D', 'When.Window;Cost.Token(zielony);DiceReroll', 'Window(ModifyAttackDice);Window(ModifyDefenseDice)', 'P.13.3', '', ''),
'larmadacy': ('D', 'Passive;Hook.ActWhileStressed;Cond.HasToken;Hook.ActionColor;Cond.Stressed', 'Hook(ActWhileStressed);Hook(ActionColor)', 'P.13.4', '', ''),
'lattsrazzi': ('D', 'When.Window;Cond.Stressed(Attacker);Cost.TokenOf;DiceChange', 'Window(ModifyDefenseDice)', 'P.13.3', '', ''),
'leebo-swz103': ('D', 'When.Event;GrantAction(OnBarOf This)', 'NEW:Ev.Repaired', 'P.13.2', '', ''),
'leiaorgana': ('D', 'When.Phase;Cost.Charge;ForEach{Friendly};Timed;Hook.DialColor', 'Phase(Activation,Start)', 'P.13.4', '', ''),
'leiaorgana-resistance': ('D', 'When.Event;Cond.Maneuver(nie stop);Cost.Force;Timed(Ev);Hook.DialColor', 'Event(DialRevealed)', 'P.13.4', '', ''),
'lonewolf': ('D', 'When.Window;NEW:Cond.Cmp(Num,Num);Num.Count;Cost.Charge;DiceReroll', 'Window(ModifyAttackDice);Window(ModifyDefenseDice)', 'P.13.3', '', ''),
'longrangescanners-alphaclassstarwing': ('D', 'NEW:Window.DuringAction(Lock);Cost.Charge;Timed;Hook.LockRange', 'NEW:Window.DuringAction', 'P.13.4', '', ''),
'magpulsewarheads': ('D', 'Mode.Must;Cond.Attack(ThisCard);Damage;Gain;AttackFlag(CancelAllResults)', 'Event(AttackHit)', 'P.13.3', '', WPN),
'magvayarro': ('D', 'When.Event;Cond.Attack(hit);Lock(Acquire on Attacker)', 'Event(Defended)', 'P.13.3', '', ''),
'mandaloriansupercommandos': ('D', 'When.Phase;Cost.Charge;Drop(remote);extras(Remote)', 'Phase(System,During)', '14', 'W7', ''),
'mandaloriantactics-talent': ('D', 'When.Window;NEW:Cond.Cmp(Num,Num);Num.Count;NEW:DiceReroll.Face', 'Window(ModifyDefenseDice)', 'P.13.3', '', ''),
'margsablclosure': ('D', 'When.Event;Cond.Maneuver(full);NEW:Cond.MovedThrough(etap13/14);Target{Enemy,Front,1-2};Gain', 'Event(ManeuverExecuted)', '14', 'W6', '"deployed" = dokowanie etapu 14'),
'marksmanship': ('D', 'When.Window;Cond.InArc(Bullseye);DiceChange', 'Window(ModifyAttackDice)', 'P.13.3', '', ''),
'maul': ('D', 'When.Event;Gain;Recover(Force)', 'Event(DamageSuffered)', 'P.13.1', '', '"Dark Side" = budowa listy'),
'maul-crew': ('N', '', '', '-', '-', 'N: budowa listy (slot Illicit, akcja z grants)'),
'mercenary-swz103': ('D', 'Mode.Must;Transfer(Ev->This, zielony)', 'Event(ShipDestroyed)', 'P.13.2', '', ''),
'ministertua': ('D', 'When.Phase;Cond.Damaged;GrantAction(Reinforce,Red)', 'Phase(Engagement,Start)', 'P.13.2', '', ''),
'moffjerjerrod': ('D', 'When.Phase;Cost.Charge;Choose(szablon);ForEach{Friendly};May;GrantAction(Boost szablon,Red)', 'Phase(System,During)', '14', 'W6', ''),
'multimissilepods': ('D', 'When.Window;Cond.Attack(ThisCard);Cond.InArc;Choose;Cost.Charge;AttackDiceMod', 'Window(BeforeAttackRoll)', 'P.13.3', '', WPN),
'niennunb': ('D', 'Passive;Hook.DialColor', 'Hook(DialColor)', 'P.13.4', '', ''),
'niteowlcommandos': ('D', 'When.Phase;Cost.Charge;Drop(remote);extras(Remote)', 'Phase(System,During)', '14', 'W7', ''),
'niteowlsentries-crew': ('D', 'When.Phase;Cost.Charge;Mode.Must;Cond.Counter;ForEach{Enemy,0-1};Roll;If;Cond.Rolled;Damage', 'Phase(System,During);Phase(Activation,End)', 'P.13.2', '', 'rzut za kazdy statek robi wlasciciel karty'),
'nixjerd-crew': ('D', 'NEW:Window.DuringAction(Reload);Cost.Charge;Gain;ChooseCard(Device);Recover(ChargeOf)', 'NEW:Window.DuringAction', 'P.13.2', '', ''),
'noescape-battleoverendor': ('D', 'When.Window;Cond.Attack(Primary);NEW:Cond.Cmp(Num,Num);Num.Count(from Defender);NEW:DiceReroll.Face', 'Window(ModifyAttackDice)', 'P.13.3', '', ''),
'notorious': ('D', 'When.Event;Cond.InArc(Firing);Cost.Charge;Gain(Attacker);When.Window;Cond.HasToken(Defender);NEW:DiceReroll.Face', 'Event(Defended);Window(ModifyAttackDice)', 'P.13.3', '', ''),
'novicetechnician': ('D', 'When.Phase;Roll;Repair;If;Cond.Rolled;Expose', 'Phase(End,End)', 'P.13.2', '', ''),
'obiwankenobi': ('D', 'When.Event;Cond.EvToken;Cost.Force;Gain(Ev)', 'Event(TokenSpent)', 'P.13.1', '', ''),
'outmaneuver': ('D', 'Mode.Must;NEW:Cond.AttackArc;Cond.InArc(Firing);DefenseDiceMod', 'Event(AttackDeclared)', 'P.13.3', '', ''),
'overtunedmodulators': ('D', 'When.Phase;Cond.Stressed;Cost.Charge;Gain;Mode.Must;Cond.EvToken;Cond.Phase;Cond.Counter', 'Phase(System,During);Event(TokenRemoved)', 'P.13.1', '', ''),
'partinggift-battleoverendor': ('D', 'When.Event;ChooseCard(Device);Cost.ChargeOf;Drop|Launch(bomba)', 'Event(ShipDestroyed)', '14', 'W7', ''),
'partinggift-legendsandrelics': ('D', 'When.Event;ChooseCard(Device);Cost.ChargeOf;Drop|Launch(bomba)', 'Event(ShipDestroyed)', '14', 'W7', ''),
'passivesensors': ('D', 'When.Action;NEW:Cond.PerformActionStep;Cost.Charge;Passive;NEW:Hook.CannotBeCoordinated;Cond.Counter;When.Window;GrantAction(Calculate,Lock)', 'Window(BeforeEngage)', 'P.13.4', '', ''),
'pelimotto': ('D', 'When.Phase;GrantAction(NEW:ActionKind.DamageCard,even_stressed);When.Event;Roll;If;Cond.Rolled;Repair;Expose', 'NEW:Ev.Repaired', 'P.13.2', '', ''),
'perceptivecopilot': ('D', 'Mode.Must;NEW:Cond.EvAction;Gain', 'Event(ActionPerformed)', 'P.13.1', '', ''),
'persistenttracker-talent': ('D', 'When.Phase;Cost.Charge;Passive;Hook.ActWhileStressed;NEW:Hook.RedManeuverWhileStressed;Cond.Phase;Cond.Counter', 'Phase(System,During)', 'P.13.4', '', ''),
'pettyofficerthanisson': ('D', 'When.Event;Cond.Phase;Cond.EvToken;Cond.Stressed;Gain;Gain(Ev,EvToken)', 'Event(TokenGained)', 'P.13.1', '', ''),
'plasmatorpedoes': ('D', 'Mode.Must;Cond.Attack(ThisCard);NEW:AttackFlag.CritsNeutralizedFirst;Lose(Defender,Shield)', 'Event(AttackDeclared);Event(AttackHit)', 'P.13.3', '', WPN),
'plokoon': ('D', 'When.Phase;Cond.HasToken;Target{Friendly,cond Any(Range 0, InArc Left/Right+Range 1)};Choose;Remove;Repair', 'Phase(End,Start)', 'P.13.2', '', ''),
'precisiontunedcannons-battleoverendor': ('D', 'Mode.Must;Cond.Attack(ThisCard);Cond.InArc(Bullseye);DiceAdd', 'Window(ModifyAttackDice)', 'P.13.3', '', 'bron bez kosztu (CardAttack)'),
'predator': ('D', 'When.Window;Cond.Attack(Primary);Cond.InArc(Bullseye);DiceReroll', 'Window(ModifyAttackDice)', 'P.13.3', '', ''),
'previzsla': ('D', 'When.Event;Move(zdalny, relokacja)', 'Event(Coordinated)', '14', 'W7', 'koordynacja zdalnego Crew'),
'primeministeralmec': ('D', 'When.Event;Cond.Maneuver(White);Cond.HasToken;Gain(Ev);Mode.Must;If;Flip', 'Event(DialRevealed);Phase(End,During)', 'P.13.1', '', ''),
'primeministeralmec-sideb': ('D', 'When.Event;Cond.Maneuver(Red,full);GrantAction(Ev,Calculate|Focus,even_stressed)', 'Event(ManeuverExecuted)', 'P.13.2', '', ''),
'protectorategleb': ('D', 'When.Event;Transfer(This->EvOther)', 'Event(Coordinated)', 'P.13.2', '', ''),
'protoncannons': ('D', 'When.Window;Cond.Attack(ThisCard);DiceChange', 'Window(ModifyAttackDice)', 'P.13.3', '', WPN),
'protonrockets': ('N', '', '', '-', '-', 'N: sama bron, ' + WPN),
'proudtradition': ('D', 'Passive;Hook.ActWhileStressed;Cond.HasToken;Mode.Must;ChooseBy(Defender);Cost.Token;Damage;Flip', 'Hook(ActWhileStressed);Event(AttackEnd)', 'P.13.4', '', ''),
'proudtradition-sideb': ('D', 'Passive;Hook.ActionColor', 'Hook(ActionColor)', 'P.13.4', '', ''),
'pushthelimit-battleoverendor': ('D', 'When.Event;Cond.Maneuver(Red,full);NEW:Cond.EvAction(Red);Cond.HasToken;Gain;Remove', 'Event(ManeuverExecuted);Event(ActionPerformed)', 'P.13.1', '', ''),
'pz4co': ('D', 'When.Phase;Target{Friendly,1-2};Choose;Transfer;NEW:Cond.RevealedManeuver', 'Phase(Activation,End)', 'P.13.1', '', ''),
'qira': ('D', 'Passive;Hook.IgnoreObstacles(etap13);NEW:Cond.LockOn(przeszkoda)', 'Hook(przeszkody)', '13', '', 'namierzenie przeszkody'),
'r0gr-crew': ('D', 'Passive;Hook.ActWhileStressed;Cond.HasToken;Mode.Must;NEW:Cond.EvAction;Gain', 'Hook(ActWhileStressed);Event(ActionPerformed)', 'P.13.4', '', ''),
'r2d2-crew': ('D', 'When.Phase;Cond.Damaged;Cond.Counter(Shield);Roll;Recover;If;Cond.Rolled;Expose', 'Phase(End,During)', 'P.13.2', '', ''),
'reckless-battleoverendor': ('D', 'Passive;NEW:Hook.MoveVariant(Boost/BarrelRoll,1-turn);Roll;If;Gain', 'etap 14: wariant akcji z ruchem', '14', 'W6', ''),
'relaysystem-tiephphantom': ('D', 'When.Event;Lock(Acquire on EvOther);Cost.LockOn(Defender);Target{Friendly,other,0-1};Lock(Acquire)', 'Event(LockAcquired);Event(AttackHit)', 'P.13.3', '', ''),
'riggedcargochute': ('D', 'When.Action;Cost.Charge;Drop(loose cargo);extras(Device)', '', '14', 'W7', ''),
'rookkast': ('D', 'When.Event;NEW:Cond.EvAction(Red);Gain;When.Window;Cond.HasToken;DiceChange', 'Event(ActionPerformed);Window(ModifyAttackDice)', 'P.13.3', '', ''),
'rosetico': ('D', 'When.Window;Cost.DieResult;Lock(Acquire)', 'Window(ModifyAttackDice);Window(ModifyDefenseDice)', 'P.13.3', '', ''),
'ruthless': ('D', 'When.Window;Target{Friendly,other,0-1 from Defender};Damage;DiceChange', 'Window(ModifyAttackDice)', 'P.13.3', '', ''),
'sabinewren': ('D', 'When.Setup;CardToken(Place);When.Event;Cost.CardToken;Gain(Ev)', 'Setup;Ev.Detonated(etap14)', '14', 'W7', ''),
'sabinewren-crew': ('D', 'When.Setup;Mode.Must;Condition(Assign);When.Event;Target{Friendly,other};Perform(Coordinate)', 'Setup;Event(Coordinated)', 'P.13.2', '', 'dodatkowa koordynacja = Perform po momencie Coordinated (limit PerMoment)'),
'satinekryze': ('D', 'When.Phase;Cost.Charge;ForEach{Friendly};Choose;Gain', 'Phase(Engagement,Start)', 'P.13.1', '', ''),
'saturationrockets-alphaclassstarwing': ('D', 'When.Window;Cond.InArc(Front);Cost.Charge;AttackDiceMod;When.Event;Target{Any,other,0-1 from Defender};BonusAttack;NEW:BonusAttack.IgnoreReqCost', 'Window(BeforeAttackRoll);Event(AttackEnd)', 'P.13.3', '', WPN),
'saturationsalvo': ('D', 'When.Window;Cond.Attack(Torpedo|Missile);Cost.ChargeOf(bron);NEW:Step.ForceReroll', 'Window(ModifyDefenseDice)', 'P.13.3', '', ''),
'savageopress': ('D', 'When.Event;Cond.EvToken;Cost.Force;Gain(Ev)', 'Event(TokenGained)', 'P.13.1', '', ''),
'sawgerrera': ('D', 'When.Window;Damage;DiceChange(all)', 'Window(ModifyAttackDice)', 'P.13.3', '', 'obrazenie z karty po ataku (ograniczenie 12b)'),
'seasonednavigator': ('D', 'When.Event;NEW:Step.SetDial;Timed;Hook.DialColor', 'Event(DialRevealed)', '14', 'W6', 'dzis not_ported w abilities.json (Other maneuver)'),
'seekermissiles-legendsandrelics': ('D', 'When.Window;Cond.Attack(ThisCard);Choose;Cost.Charge;DiceChange', 'Window(ModifyAttackDice)', 'P.13.3', '', WPN),
'seekermissiles-swz103': ('D', 'When.Window;Cond.Attack(ThisCard);Choose;Cost.Charge;DiceChange', 'Window(ModifyAttackDice)', 'P.13.3', '', WPN),
'selfless': ('D', 'NEW:Window.BeforeNeutralize;Cond.Side;Cond.Range;Cond.InArc(Firing of Attacker);Damage;DiceCancel', 'NEW:Window.BeforeNeutralize', 'P.13.3', '', ''),
'seventhsister': ('D', 'When.Event;Cond.EvToken;Cost.Force;ReplaceEvent;Choose;Gain(Ev)', 'Event(TokenGained)', 'P.13.2', '', ''),
'silenthunter-tiephphantom': ('D', 'When.Event;Target{Enemy,Bullseye};Lock(Acquire)', 'Ev.Decloaked(etap14)', '14', 'W6', ''),
'snapshot': ('D', 'When.Event;BonusAttack(ThisCard,Ev);NEW:AttackFlag.NoAttackMods', 'Event(ManeuverExecuted)', 'P.13.3', '', 'atak dodatkowy poza faza walki'),
'squadleader': ('D', 'Timed(EvOther);NEW:Hook.ActionBarLimit(OnBarOf)', 'Event(Coordinated)', 'P.13.4', '', ''),
'starbirdslash': ('D', 'When.Event;Cond.Maneuver(full);Target{Enemy};NEW:Cond.MovedThrough(etap13/14);Gain;If;Cond.InArc', 'Event(ManeuverExecuted)', '13', '', ''),
'stealthgambit-tiephphantom': ('D', 'When.Event;Cond.Side;Cond.InArc;Cond.HasToken(Cloak);Gain;Remove;BonusAttack;Mode.Must', 'Event(AttackHit);Phase(Engagement,End)', '14', 'W6', 'maskowanie = etap 14'),
'supremeleadersnoke': ('S', 'Special;ChooseShips;Cost.Force', 'Phase(System,During)', 'P.13.5', '', 'S: odslona tarcz przeciwnika (informacja ukryta, commit tarcz); koszt = liczba celow'),
'swarmtactics': ('D', 'When.Phase;Target{Friendly,1};Timed;Hook.Initiative;NEW:Timed.ValueNum', 'Phase(Engagement,Start)', 'P.13.4', '', 'wartosc = inicjatywa tego statku (Num, nie stala)'),
'swiftapproach-swz98': ('D', 'When.Event;Cond.Phase;GrantAction(BarrelRoll|Boost,White,even_stressed)', 'Ev.DeviceDropped(etap14)', '14', 'W7', ''),
'syncedlasercannons': ('D', 'Mode.Must;Cond.Attack(ThisCard);Cond.HasToken;NEW:AttackFlag.NoRangeBonus', 'Event(AttackDeclared)', 'P.13.3', '', 'bron bez kosztu (CardAttack)'),
'tacticalofficer': ('N', '', '', '-', '-', 'N: w danych tylko tekst fabularny; zdolnosc = biala koordynacja z grants/restrictions (pasek akcji z danych)'),
'talmerrik': ('D', 'When.Setup;Mode.Must;Target{Enemy};Condition(Assign);When.Action;NEW:Cond.HasCondition', 'Setup', 'P.13.2', '', ''),
'thechild': ('D', 'When.Setup;Condition(Assign);NEW:Target.ByOpponent;Passive;NEW:Hook.ForceNoRecur;Mode.Must;NEW:Cond.DamagedThisAttack;Recover', 'Setup;Event(Defended)', 'P.13.4', '', ''),
'thechild-crew': ('D', 'Mode.Must;NEW:Cond.DamagedThisAttack;Recover(Force)', 'Event(Defended)', 'P.13.3', '', ''),
'themandalorian': ('D', 'Mode.Must;NEW:Cond.DefendedThisRound;Recover(Force)', 'Phase(End,During)', 'P.13.1', '', ''),
'thrawn-legendsandrelics': ('D', 'NEW:Window.DuringAction(Jam|Coordinate);Cost.Charge;Timed;Hook.CoordinateRange;NEW:Hook.JamRange;When.Event;NEW:Cond.EvAction;GrantAction(Jam|Coordinate,Red)', 'NEW:Window.DuringAction;Event(ActionPerformed)', 'P.13.4', '', ''),
'tierfonbellyrun': ('D', 'Passive;Hook.przeszkody(etap13);NEW:AttackFlag.NoReroll;NEW:Cond.ObstacleInRange(etap13)', 'Hook(przeszkody);Event(AttackDeclared)', '13', '', ''),
'tobiasbeckett': ('S', 'Special;When.Setup', 'Setup', '13', 'W8', 'S: przestawienie przeszkody z warunkami odleglosci (geometria rozstawienia)'),
'todo360-crew': ('D', 'When.Phase;Cost.Charge;Cost.Token;Gain', 'Phase(System,During)', 'P.13.1', '', ''),
'topcover-swz98': ('D', 'When.Event;NEW:Cond.NoDeviceThisRound;Launch;Passive;Hook.IgnoreFriendlyDevices(etap14)', 'Event(Defended)', '14', 'W7', ''),
'trackingfob': ('D', 'When.Setup;NEW:Target.ByOpponent;NEW:Cond.Limited;Condition(Assign);Passive;Hook.LockRange;NEW:Cond.HasCondition', 'Setup;Hook(LockRange)', 'P.13.4', '', ''),
'tractorbeam': ('N', '', '', '-', '-', 'N: ' + ONHIT),
'trajectorysimulator': ('D', 'Passive;Hook.LaunchTemplate(etap14)', 'Ev.DeviceDropped(etap14)', '14', 'W7', ''),
'treacherous': ('D', 'When.Window;Target{Any,cond NEW:Cond.ObstructedBy(etap13)};Cost.Charge;DiceCancel;Gain;Mode.Must;Recover', 'Window(ModifyDefenseDice);Event(ShipDestroyed)', '13', '', ''),
'trickshot': ('D', 'Passive;Hook.AttackDice;Cond.Attack(obstructed)', 'Hook(AttackDice)', '13', '', 'zaslonienie przez przeszkode = etap 13'),
'tristanwren': ('D', 'When.Window;Cond.Side(Attacker);Cond.Range;NEW:Cond.AttackArc(RangeBonus);Cost.Charge;DiceChange', 'Window(ModifyAttackDice)', 'P.13.3', '', ''),
'truegrit-swz98': ('D', 'When.Phase;Cond.HasToken;Gain;Remove', 'Phase(Activation,End)', 'P.13.1', '', ''),
'underslungblastercannon': ('D', 'When.Event;BonusAttack(ThisCard,Ev);NEW:AttackFlag.OnlyLockMods', 'Event(ManeuverExecuted)', 'P.13.3', '', WPN),
'unkarplutt': ('D', 'When.Event;NEW:Cond.ManeuverPartial;Damage;GrantAction;NEW:ActionFilter.Color(White)', 'Event(ManeuverExecuted)', 'P.13.2', '', ''),
'ursawren': ('D', 'Passive;NEW:Hook.MaxLocks;When.Event;Cond.SameSide(EvOther);Cond.Range;GrantAction(Lock)', 'Event(LockAcquired)', 'P.13.4', '', ''),
'vengeful-battleofyavin': ('D', 'When.Event;NEW:Cond.Limited;Choose;Remove;Recover(ChargeOf karta statku)', 'Event(ShipDestroyed)', 'P.13.2', '', ''),
'withoutatrace-tiephphantom': ('D', 'When.Event;Cond.EvToken(Cloak);Remove;Passive;NEW:Hook.CannotBeLocked', 'Event(TokenGained)', '14', 'W6', 'maskowanie = etap 14'),
'wolfpack': ('D', 'When.Event;Cond.InArc(Firing);Gain(Ev);Lock(Acquire Ev on Attacker)', 'Event(Defended)', 'P.13.2', '', ''),
'wolfpack-siegeofcoruscant': ('D', 'When.Window;Target{Friendly,cond NEW:Cond.PilotIs};Cost.TokenOf(lock na Defender);DiceReroll', 'Window(ModifyAttackDice)', 'P.13.3', '', ''),
'xx23sthreadtracers': ('D', 'Mode.Must;Cond.Attack(ThisCard);ForEach{Friendly,1-3 from Defender};May;Lock(Acquire);AttackFlag(CancelAllResults)', 'Event(AttackHit)', 'P.13.3', '', WPN + '; wymaganie "[Focus], [Calculate], or [Lock]" w nietypowym zapisie - sprawdzic attack_terms'),
'yoda': ('D', 'When.Event;Cond.Maneuver(Purple,full);NEW:Cond.EvAction(Purple);Cost.Force;Recover(Ev,Force)', 'Event(ManeuverExecuted);Event(ActionPerformed)', 'P.13.1', '', ''),
'zeborrelios': ('D', 'Passive;NEW:Hook.Range0FocusSpend', 'Hook(nowy)', 'P.13.4', '', ''),
'zoriibliss-legendsandrelics': ('D', 'When.Event;Cond.HasToken(Ev,Jam);Cond.EvToken;Cost.Charge;Gain(This,EvToken)', 'Event(TokenRemoved)', 'P.13.1', '', ''),
'zuckuss': ('D', 'When.Window;Cond.Stressed;Gain;NEW:Step.ForceReroll', 'Window(ModifyDefenseDice)', 'P.13.3', '', ''),
}

FALA14 = {'W6', 'W7'}


def main():
    with open(PATH, encoding='utf-8', newline='') as f:
        rows = list(csv.DictReader(f))
    assert len(rows) == 275, len(rows)
    missing, extra = [], set(C) - {r['xws'] for r in rows}
    for r in rows:
        u = r['uwaga'].split(' ; P.14.0: ')[0]
        r['uwaga'] = u
        if r['same_as']:
            assert r['xws'] not in C, r['xws']
            for k in ('klasa', 'potrzeby', 'zdarzenia', 'etap_silnika', 'fala'):
                r[k] = ''
            continue
        if r['xws'] not in C:
            missing.append(r['xws'])
            continue
        kl, pot, zd, etap, fala, note = C[r['xws']]
        if kl == 'N':
            etap, fala = '-', '-'
        elif kl == 'S':
            fala = 'W8'
            assert note.startswith('S:'), r['xws']
        else:
            if etap == '14':
                assert fala in FALA14, r['xws']
            else:
                assert not fala, r['xws']
                fala = FALA[etap]
            if r['xws'] in W0:
                fala = 'W0'
                note = (note + '; ' if note else '') + W0[r['xws']]
        r['klasa'], r['potrzeby'], r['zdarzenia'], r['etap_silnika'], r['fala'] = kl, pot, zd, etap, fala
        if note:
            r['uwaga'] = (u + ' ; P.14.0: ' + note) if u else ('P.14.0: ' + note)
    if missing or extra:
        sys.exit('brak: %s\nnadmiar: %s' % (missing, sorted(extra)))
    with open(PATH, 'w', encoding='utf-8', newline='') as f:
        w = csv.DictWriter(f, fieldnames=COLS, lineterminator='\n')
        w.writeheader()
        w.writerows(rows)
    report(rows)


def report(rows):
    cl = [r for r in rows if not r['same_as']]
    for label, sel in (('XWA', [r for r in cl if r['xwa'] == 'tak']),
                       ('pusty rulesets', [r for r in cl if r['xwa'] != 'tak'])):
        print(label, len(sel), dict(Counter(r['klasa'] for r in sel)))
        print('  fala', dict(sorted(Counter(r['fala'] for r in sel).items())))
        print('  etap', dict(sorted(Counter(r['etap_silnika'] for r in sel).items())))
    print('same_as', sum(1 for r in rows if r['same_as']))
    new = Counter()
    for r in cl:
        for k in set(re.findall(r'NEW:[A-Za-z0-9.]+', r['potrzeby'] + ';' + r['zdarzenia'])):
            new[k] += 1
    for k, v in sorted(new.items(), key=lambda kv: -kv[1]):
        print('  %-40s %d' % (k, v))
    print('S:', [r['xws'] for r in cl if r['klasa'] == 'S'])
    # 15 losowych kart D spoza P.11 (ziarno stale) do samples-upgrades-a.ron
    # pula: bez W0 (maja juz probki P.13.x), tylko etapy P.13.1-P.13.4 (ruch, urzadzenia i przeszkody slownik P-D14 dzis zostawia etapom 13-14)
    pool = sorted(r['xws'] for r in cl if r['klasa'] == 'D' and not r['uwaga'].startswith('P.11')
                  and r['etap_silnika'].startswith('P.13.') and r['fala'] != 'W0')
    print('pula probek', len(pool))
    print('probki:', sorted(random.Random(1400).sample(pool, 15)))


if __name__ == '__main__':
    main()
