# Klasyfikacja kart do automatyzacji zdolności: docs\automation\pilots-a.csv (PLAN.md P.14.0, krok 2).
# Uruchamiać z korzenia repo: python -I tools/automation\classify_pilots_a.py
# Wypełnia klasa, potrzeby, zdarzenia, etap_silnika, fala dla wierszy bez same_as; powód S/N i uwagi
# trafiają na koniec kolumny `uwaga` po znaczniku " ; klasyfikacja: ". Ponowne uruchomienie daje ten sam plik.
# Wypisuje też 15 losowych kart D spoza P.11 (ziarno stałe) do próbek RON.
import csv
import io
import random
import sys

CSV = "docs/automation/pilots-a.csv"
MARK = " ; klasyfikacja: "

# xws | klasa | potrzeby | zdarzenia | etap | fala (puste = z etapu) | uwaga/powód
TABLE = r"""
aaylasecura|D|Cond::Side;Cond::InArc(Front);Cond::Range;Step::DiceChange|Window::ModifyDefenseDice|P.13.3||karta wroga atakującego: klika właściciel Aayli w oknie obrońcy
adigallia|D|Cond::Attack(range);Cond::Is;Cost::Force;Step::Timed|Window::BeforeAttackRoll;Hook::RangeBonus|P.13.4||dwie zdolności (obrona, atak)
adonfox-battleoverendor|D|Passive;Cond::Stressed|Hook::DefenseDice|P.13.4||
ahsokatano|D|TargetSpec(Friendly,range);Cond::Maneuver(full);Cost::Force;Step::GrantAction(Any,even_stressed)|Ev::ManeuverExecuted|P.13.2||
ahsokatano-rz1awing|D|TargetSpec(Friendly,range);Cond::Maneuver(full);Cost::Force;Step::GrantAction(Any,even_stressed)|Ev::ManeuverExecuted|P.13.2||
airencracken|D|TargetSpec(Friendly,other,range);Step::GrantAction(Any,color Red)|Ev::AttackEnd|P.13.2||
alexsandrkallus|D|NEW:AttackHistory;Step::DefenseDiceMod|NEW:Window::BeforeDefenseRoll|P.13.3||warunek "atakujący modyfikował kości" i okno przed rzutem obrony
anakinskywalker|D|Cond::Maneuver(full);NEW:CondCount;Cost::Force;Step::Remove(Stress)|Ev::ManeuverExecuted|P.13.1||"jeśli jest wrogi statek w łuku" = porównanie Count(ShipSet)
anakinskywalker-eta2actis|D|NEW:ShipName;NEW:CondCount;Cost::Force;Step::Remove(Color Red)|Ev::ManeuverExecuted|P.13.1||podmiot: ty albo przyjazny Obi-Wan; porównanie liczby wrogów i przyjaciół wokół Ev
anakinskywalker-nabooroyaln1starfighter|D|Cost::Force;Step::Move(etap 14)|Window::BeforeActivate|14||beczka poza akcją = Step::Move z etapu 14; "przed ujawnieniem" = BeforeActivate
anakinskywalker-siegeofcoruscant|D|NEW:ShipName;NEW:CondCount;Cost::Force;Step::GrantAction(BarrelRoll)|Ev::ManeuverExecuted|14||
ap5|D|Cond::HasToken(Stress Eq 1);Step::Timed|Ev::Coordinated;Hook::ActWhileStressed|P.13.4||wątpliwe: Timed musi zadziałać przed akcją z koordynacji (kolejność momentu Coordinated)
arvelcrynyd|S|Passive;Cond::Attack(range 0)|Hook::RangeBonus|14|W8|nieudany boost przez najechanie rozpatrzony jak częściowy manewr: zmiana zasady ruchu (geometria etapu 14), 1 karta; zasięg 0 jak 1 = Passive RangeBonus
arvelcrynyd-battleoverendor|D|Step::Gain(Strain);Step::DiceChange|Window::ModifyDefenseDice|P.13.3||
axe|D|TargetSpec(Friendly,range,arc AnyOf(Left,Right));Step::Transfer(Color Green)|Ev::Defended;Ev::AttackEnd|P.13.1||
axe-siegeofcoruscant|D|TargetSpec(Friendly,other,range,arc AnyOf(Left,Right));NEW:ShipName;Step::Lock(Acquire)|Ev::AttackEnd|P.13.2||filtr "ma zdolność Born for This"
backstabber-battleofyavin|D|Passive;Cond::Attack(Primary);NEW:CondCount;NEW:ShipName|Hook::AttackDice|P.13.4||
barrissoffee|D|Cond::Range;Cond::InArc(Bullseye);Cost::Force;Step::Choose;Step::DiceChange|Window::ModifyAttackDice|P.13.3||klik w oknie przyjaznego atakującego
benthictwotubes|D|Cond::EvAction(Focus);TargetSpec(Friendly,other,range);Step::Transfer(Focus)|Ev::ActionPerformed|P.13.1||
biggsdarklighter|D|Cond::InArc(Firing);Step::Choose;Step::Damage;Step::DiceCancel|Window::ModifyDefenseDice|P.13.3||okno przyjaznego obrońcy przed neutralizacją
biggsdarklighter-battleofyavin|D|TargetSpec(Friendly,other,range);Step::Timed;NEW:TimedNum;NEW:UntilPhase|Phase(System,During);Hook::Initiative|P.13.4||wartość = inicjatywa celu, czas do końca fazy aktywacji
bodhirook|S|Passive|Hook::LockRange|P.13.5|W8|zasięg namierzania liczony od dowolnego przyjaznego statku i na obiekty (przeszkody): hak bez źródła w słowniku, 1 karta
bodicavenj|D|Cond::HasToken(Deplete);Step::BonusAttack(Primary,target EvOther);Step::Gain(Deplete)|Ev::Defended|P.13.3||kroki po ataku dodatkowym (przebieg idzie dalej); wpis w abilities.json (W0 nie: etap P.13.3)
bokatankryze|D|Step::Gain(Deplete);NEW:ObjectTarget;TargetSpec(Friendly,other);Step::Perform(Lock)|Ev::ManeuverExecuted|13||cel = obiekt (też przeszkoda)
boost|D|NEW:CondCount;NEW:RevealedManeuver;Step::GrantAction(Boost)|Phase(Engagement,Start)|14||
braylenstramm|D|Cond::Stressed;Step::DiceReroll(2)|Window::ModifyAttackDice;Window::ModifyDefenseDice|P.13.3||
braylenstramm-battleoverendor|D|NEW:CondCount;NEW:ShipName;Cond::Stressed;Step::Gain(Focus)|Phase(Engagement,Start)|P.13.1||
broadside|D|Cond::Attack(Turret);NEW:TurretIndicator;Step::DiceChange|Window::ModifyAttackDice|P.13.3||położenie wskaźnika wieżyczki
captaindobbs|D|Cond::InArc(Firing);Cond::Ionized;Step::Gain(Ion);Step::DiceCancel|Window::ModifyDefenseDice|P.13.3||okno przyjaznego obrońcy; wpis w abilities.json (W0 nie: etap P.13.3)
captainferoph|D|Cond::HasToken(Attacker,Color Green);Step::Choose;Step::DiceChange|Window::ModifyDefenseDice|P.13.3||"blank or focus": dwie opcje, bo DiceChange ma jedno from
captainhark|D|NEW:ManeuverOption;Step::Flip(Upgrade Configuration)|Ev::DialRevealed;Ev::ManeuverExecuted|14||maneuver_options już w abilities.json; obowiązkowa zamiana i przewrócenie Swivel Wings
captainjonus|D|Cond::Range;Cond::Attack(Slot Torpedo/Missile);Step::DiceReroll(2)|Window::ModifyAttackDice|P.13.3||
captainjonus-swz98|D|Mode::Must;Step::Gain(Evade)|Ev::DeviceDropped|14|W7|zdarzenie także dla wystrzelenia
captainkagi|D|TargetSpec(count 1-16);Step::ForEach;Step::Lock(MoveAll)|Phase(Engagement,Start)|P.13.2|W0|próbka P-D14
captainoicunn|D|Passive;Cond::Attack(range 0)|Hook::RangeBonus|P.13.4||"traktuj zasięg 0 jak 1"
captainrex|D|Mode::Must;Step::Condition(Assign suppressivefire)|Ev::AttackEnd|P.13.2||
captainyorr-battleoverendor|D|Cond::Attack(Primary,hit);Cost::Charge;Step::BonusAttack(Slot Cannon)|Ev::AttackEnd|P.13.3||
carnorjax-legendsandrelics|D|Cond::InArc(Front);Cond::Range;Cost::Force;Step::Timed|Window::BeforeAttackRoll;Hook::NoDiceMods|P.13.4||dwie zdolności (wróg broni się / atakuje)
cassianandor|D|TargetSpec(Friendly,range);Step::Remove(Stress)|Phase(Activation,Start)|P.13.1||
chewbacca|D|Cost::Charge;NEW:DamageReplace|Ev::DamageCardDealt|P.13.2||odkryta karta zastąpiona zakrytą (ReplaceEvent dla kart uszkodzeń)
chopper|D|Mode::Must;Step::ForEach(Where Enemy range 0);Step::Gain(Jam,2)|Phase(Engagement,Start)|P.13.1||
cienaree|D|Mode::Must;Cond::Destroyed;Step::Gain(Stress);Step::Remove(Stress)|Ev::AttackEnd;Ev::ShipDestroyed|P.13.2||
clanwrenvolunteer|D|Cond::Attack(range 1);NEW:CondCount;NEW:RevealedManeuver;Step::DiceReroll(1)|Window::ModifyAttackDice|P.13.3||
coloneljendon|S|Cost::Charge|Phase(Activation,Start);Hook::LockRange|P.13.5|W8|przyjazne statki muszą namierzać poza zasięgiem 3 do końca rundy: przymus zamiast premii, reguła spoza haków
coloneljendon-battleoverendor|D|Cond::Counter(Shield Eq 0);Step::DiceChange|Window::ModifyDefenseDice|P.13.3||
colonelvessery|D|Cond::HasToken(Defender,Lock);Step::Lock(Acquire)|Window::ModifyAttackDice|P.13.3||
commandantgoran|D|Mode::Must;TargetSpec(Friendly,range,cond Initiative Lt);Num::Initiative;Step::Gain(Evade);Step::Remove;NEW:TokenSelExcept|Phase(Engagement,Start)|P.13.1||"non-stress red token"
contrail|D|NEW:RevealedManeuver;Step::DiceChange(kości przeciwnika)|Window::ModifyAttackDice;Window::ModifyDefenseDice|P.13.3||
corranhorn|D|Passive;Step::BonusAttack;Step::Later|Window::AtInitiative(0);Hook::ExtraEngageStep|P.13.4|W0|próbka P-D14
corranhorn-t65xwing|D|Cond::HasToken(Lock);TargetSpec(Friendly);Step::Lock(Break);Step::Lock(Acquire)|Ev::AttackDeclared|P.13.3||przeniesienie namierzenia przyjaznego statku z ciebie na obrońcę
countdown|D|Cond::Stressed;Step::Damage;Step::Gain(Stress);Step::AttackFlag(CancelAllResults)|NEW:Window::AfterNeutralize|P.13.3||
countessryad|D|NEW:ManeuverOption|Ev::DialRevealed|14||maneuver_options w abilities.json; podniesienie trudności jako część zamiany
darkcurse-battleofyavin|D|Mode::Must;Step::Timed(Attacker)|Ev::AttackDeclared;Hook::NoDiceMods|P.13.4||
darthvader|D|Cost::Force;Step::GrantAction(Any)|Ev::ActionPerformed|P.13.2||
darthvader-battleofyavin|D|Cost::Force;Step::DiceChange(Blank->Hit)|Window::ModifyAttackDice|P.13.3||
darthvader-tieddefender|S|Cost::Force;Step::DiceChange(Blank->Hit)|Window::ModifyAttackDice|P.13.5|W8|zakaz wydawania Mocy poza atakiem (blokada kosztów innych kart): reguła spoza haków, 1 karta; część kości = D
dashrendar|D|Passive|Hook::IgnoreObstacles(etap 13)|13||
dashrendar-swz103-rebelalliance|D|Passive;Cond::Phase(Engagement)|Hook::IgnoreObstacleEffects(etap 13)|13||
dashrendar-swz103-sl-rebelalliance|D|Cond::EvToken(Color Red);NEW:EvCause;TargetSpec(Friendly,other,range);Step::Transfer|Ev::TokenGained;Ev::ObstacleHit|13||żeton z przyczyny "przeszkoda"
deathfire|D|Step::BonusAttack;Step::Drop/Launch(etap 14)|Ev::ShipDestroyed|14|W7|wątpliwe: atak i urządzenie zniszczonego statku przed usunięciem
deathfire-swz98|D|Cond::Maneuver(speed 3-5,full);Cost::Charge(2);Step::Drop/Launch(etap 14)|Ev::ManeuverExecuted|14|W7|szablon prosta 3; "nie zrzucał w tej rundzie" = zasada urządzeń etapu 14
deathrain|D|Step::GrantAction(Any)|Ev::DeviceDropped|14|W7|zdarzenie także dla wystrzelenia
delmeeko|D|Cond::Range;Cond::Damaged(Attacker);Step::DiceReroll(1)|Window::ModifyDefenseDice|P.13.3||
derekklivian|D|Cond::EvToken(Lock);Step::Remove(Color Red)|Ev::LockAcquired;Ev::TokenSpent|P.13.2|W0|wpis w abilities.json
dextiree-battleofyavin|D|NEW:CondCount;Step::DefenseDiceMod|NEW:Window::BeforeDefenseRoll|P.13.3||
dineeellberger|D|Mode::Must;NEW:RevealedManeuver;Step::Timed|Ev::AttackDeclared;Hook::NoDiceMods|P.13.4||
dirkullodin|D|Cond::Maneuver(Red,full);Cond::EvAction;NEW:EvActionColor;TargetSpec(Enemy,arc Front,range 1);Step::Lock(Acquire)|Ev::ManeuverExecuted;Ev::ActionPerformed|P.13.2||
doubleedge|D|Cond::Attack(Turret/Missile,hit false);Step::BonusAttack(Any)|Ev::AttackEnd|P.13.3||wątpliwe: "inna broń" bez wykluczenia w WeaponSel
drift|D|Cond::HasToken(Eq 1);NEW:TokenSelExcept;Step::DiceReroll(1)|Window::ModifyAttackDice|P.13.3||
duchess|S|Passive|Hook(etap 14: lotki)|14|W8|zmienia zdolność statku Adaptive Ailerons (opcjonalna, mimo stresu): reguła ruchu etapu 14, 1 karta
dutchvander|D|Cond::EvAction(Lock);TargetSpec(Friendly,other,range);Step::Lock(Acquire on EvOther);NEW:ObjectTarget|Ev::ActionPerformed|13||namierzony obiekt może być przeszkodą
dutchvander-battleofyavin|D|Mode::Must;Cond::EvToken(Lock);TargetSpec(Friendly,other,range);Step::May;Step::Lock(Acquire on Defender)|Ev::TokenSpent|P.13.3||
echo|D|Passive|Hook::DecloakTemplate(etap 14)|14||
echo-ssl|D|NEW:GrantEvAction;Cost::Charge;Step::GrantAction(akcja z momentu,color White)|Ev::ActionPerformed|14||ta sama akcja co wróg (może być ruchem); filtr "akcja z paska"
edriotwotubes|D|Cond::HasToken(Focus);Step::GrantAction(Any)|Window::BeforeActivate|P.13.2||
esegetuketu|S||Window::ModifyAttackDice;Window::ModifyDefenseDice|P.13.5|W8|inny statek wydaje twoje żetony skupienia jak swoje (zmiana zasady wydawania żetonów)
evaanverlaine|D|Cost::Token(Focus);TargetSpec(Friendly,range);Step::Timed(EndOfRound)|Phase(Engagement,Start);Hook::DefenseDice|P.13.4||
ezrabridger|D|Cond::Stressed;Cost::Force;Step::Choose;Step::DiceChange(2)|Window::ModifyAttackDice;Window::ModifyDefenseDice|P.13.3||
ezrabridger-sheathipedeclassshuttle|D|Cond::Stressed;Cost::Force;Step::Choose;Step::DiceChange(2)|Window::ModifyAttackDice;Window::ModifyDefenseDice|P.13.3||
fennrau-fangfighter|D|NEW:WindowOther;NEW:CondCount;NEW:TokenSelExcept;Step::Remove|Window::BeforeEngage|P.13.1||okno BeforeEngage innego statku (ShipRef aktywnego statku)
fennrau-sheathipedeclassshuttle|D|NEW:WindowOther;Cond::Stressed;Step::Gain(Stress);Step::Timed;NEW:Hook::NoTokenDiceMods|Window::BeforeEngage|P.13.4||okno wroga w łuku; zakaz tylko modyfikacji żetonami
fifthbrother|D|Cond::Attack(hit);Cost::Force(2);Step::DiceAdd(Crit)|NEW:Window::AfterNeutralize|P.13.3||
flightleaderubbel|D|NEW:AttackHistory;Step::BonusAttack(target EvOther)|Ev::Defended|P.13.3||"dostał kartę uszkodzenia" (Cond::Attack.faceup_dealt z P.13.0 obejmuje tylko odkrytą)
garsaxon|D|Cond::Attack(Primary);Cond::InArc(Rear);Cost::Charge;Step::AttackDiceMod|Window::BeforeAttackRoll|P.13.3||okno przyjaznego atakującego
garvendreis|D|Cond::EvToken(Focus);TargetSpec(Friendly,other,range);Step::Gain(Focus)|Ev::TokenSpent|P.13.1|W0|próbka P-D14 (garvendreis-t65xwing)
gavindarklighter|D|Cond::InArc(Front);Step::DiceChange(Hit->Crit)|Window::ModifyAttackDice|P.13.3||okno przyjaznego atakującego
gavynsykes|D|NEW:RevealedManeuver;NEW:RerollFace;Step::DiceReroll|Window::ModifyAttackDice;Window::ModifyDefenseDice|P.13.3||
gemmersojan-battleoverendor|D|Step::Gain(Strain);Step::DiceChange(2)|Window::ModifyDefenseDice|P.13.3||
gideonhask|D|Passive;Cond::Damaged(Defender)|Hook::AttackDice|P.13.4||
ginamoonsong|D|Mode::Must;Cond::Stressed;TargetSpec(Friendly,other,range);Step::Transfer(Stress)|Phase(Engagement,Start)|P.13.1||
ginamoonsong-battleoverendor|D|NEW:CondCount;NEW:ShipName;TargetSpec(Enemy);Step::Lock(Acquire)|Phase(Engagement,Start)|P.13.2||
goji|D|NEW:CountDevices;NEW:DiceModNum;Step::DefenseDiceMod|NEW:Window::BeforeDefenseRoll|14|W7|liczba przyjaznych bomb w zasięgu 0-1 obrońcy
grandinquisitor|D|Cond::Attack(range);Cost::Force;Step::Timed|Window::BeforeAttackRoll;Hook::RangeBonus|P.13.4||
hansolo-battleofyavin|D|Cond::Attack(hit);Cost::Charge;Step::GrantAction(Coordinate)|Ev::AttackEnd|P.13.3||
hansolo-modifiedyt1300lightfreighter|D|NEW:ObstacleRange;Step::DiceReroll(all)|Window::ModifyAttackDice;Window::ModifyDefenseDice|13||"nie liczy się jako przerzut": flaga przerzutu
hawk|D|Step::ForEach;NEW:RevealedManeuver;Step::May;Step::Gain(Strain);Step::GrantAction(BarrelRoll/Boost)|Phase(End,Start)|14||
hefftobber|D|Step::GrantAction(Any)|Ev::ManeuverExecuted|P.13.2||podmiot Enemy w zasięgu 0
herasyndulla|D|maneuver_options(istniejące)|Ev::DialRevealed|P.13.1|W0|działa dziś przez maneuver_options w abilities.json; programu nie trzeba
herasyndulla-asf01bwing|D|Cond::Range;Step::Choose;Step::Transfer(Focus/Evade);Step::Lock|Window::ModifyAttackDice;Window::ModifyDefenseDice|P.13.3||okno przyjaznego statku; przeniesienie namierzenia = Lock(Break)+Lock(Acquire)
herasyndulla-legendsandrelics|D|Cond::Maneuver(Red,full);TargetSpec(Friendly,other,range);Step::Perform(Coordinate)|Ev::ManeuverExecuted|P.13.2||
holokand-battleofyavin|D|NEW:CondCount;Step::ChooseCard(BelowMax);Step::Recover(ChargeOf)|Phase(System,During)|P.13.1||
hortonsalm|D|Num::Count(from Defender);Step::DiceReroll|Window::ModifyAttackDice|P.13.3||
hound|D|Cond::EvToken;Cond::HasToken(TokenSel::Ev);Step::Transfer(from Ev)|Ev::TokenGained|P.13.1||podmiot Friendly small w łuku wieżyczki
howlrunner|D|Cond::Attack(Primary);Step::DiceReroll(1)|Window::ModifyAttackDice|P.13.3||okno przyjaznego atakującego
ibtisam|D|Cond::Maneuver(full);Cond::Stressed;Step::Roll;Step::If(Rolled);Step::Remove(Stress)|Ev::ManeuverExecuted|P.13.2||
idenversio|D|NEW:ShipName;Cost::Charge;NEW:DamageReplace|Ev::DamageSuffered|P.13.3||zapobieżenie obrażeniom przed ich zadaniem (filtr TIE/ln)
idenversio-battleofyavin|D|NEW:ShipName;Cost::Charge(2);NEW:DamageReplace|Ev::DamageSuffered|P.13.3||wpis w abilities.json (W0 nie: etap P.13.3)
isbjingoist|D|TargetSpec(Enemy,arc Front,range);Step::ChooseBy;Cost::Token(Green);Step::Choose;Step::Gain|Window::BeforeEngage|P.13.1||
jag|D|Step::Lock(Acquire on EvOther)|Ev::Defended|P.13.2||podmiot Friendly w łuku bocznym
jag-siegeofcoruscant|D|Cond::HasToken(Strain);Step::Lock(Acquire)|Ev::AttackEnd|P.13.2||
jakefarrell|D|Cond::EvAction(BarrelRoll/Boost);TargetSpec(Friendly,range);Step::GrantAction(Focus)|Ev::ActionPerformed|14||ActionKind beczki i boostu dochodzi w etapie 14
janors|D|Cond::Stressed;Cond::Attack(Primary);Step::Gain(Stress);Step::AttackDiceMod|Window::BeforeAttackRoll|P.13.3||okno przyjaznego atakującego w łuku
jekporkins|D|Cond::EvToken(Stress);Step::Roll;Step::Remove;Step::If(Rolled);Step::Damage|Ev::TokenGained|P.13.2|W0|próbka P-D14
junoeclipse|D|Step::GrantAction(Boost,Red)|Ev::ActionPerformed|14||
k2so|D|Mode::Must;Cond::EvToken(Stress);Step::Gain(Calculate)|Ev::TokenGained|P.13.1||
kananjarrus|D|Cond::InArc(Firing);Cost::Force;Step::AttackDiceMod(-1)|Window::BeforeAttackRoll|P.13.3||okno przyjaznego obrońcy
kendyidele-battleoverendor|D|Cond::EvToken(Color Green);TargetSpec(Friendly,range);Step::Gain(Strain);Step::GrantAction(Focus/Evade,Red)|Ev::TokenSpent|P.13.2||
keovenzee|D|NEW:ManeuverOption;Cond::Counter(Force);Step::Recover(Force)|Ev::DialRevealed|14||maneuver_options w abilities.json bez warunku i odzyskania Mocy
kickback|D|Cond::EvAction(BarrelRoll);Step::GrantAction(Lock,Red)|Ev::ActionPerformed|14||
kickback-siegeofcoruscant|D|Cond::EvAction(BarrelRoll);Step::Choose;Step::Gain(Strain);Step::GrantAction(Lock)|Ev::ActionPerformed|14||
killer|D|NEW:NumShipStat;Step::AttackDiceMod;Step::Gain(Deplete)|Window::BeforeAttackRoll|P.13.3||kadłub obrońcy; wpis w abilities.json (W0 nie: etap P.13.3)
kitfisto|D|Cond::InArc(Bullseye);Cost::Force;Step::DiceChange|Window::ModifyDefenseDice|P.13.3||okno przyjaznego obrońcy
klick|D|Cond::HasToken(Lock);Cond::Range;Cost::Charge;Step::Timed|Window::BeforeAttackRoll;Hook::RangeBonus|P.13.4||okno cudzego ataku
knack|S||Ev::ShipDestroyed|15|W9|przekazanie wyposażonego ulepszenia Talent innemu statkowi po zniszczeniu i zwrot na koniec gry (zmiana kart eskadry w trakcie gry, punktacja)
kullbeesperado|D|Cond::EvAction(BarrelRoll/Boost);Step::Flip(Upgrade Configuration)|Ev::ActionPerformed|14||
kylekatarn|D|TargetSpec(Friendly,arc Firing);Step::Transfer(Focus)|Phase(Engagement,Start)|P.13.1||
landocalrissian-battleoverendor|D|Cost::Charge;Step::ChooseNumber;Step::Timed;NEW:TimedNum|Phase(Activation,Start);Hook::Initiative|P.13.4||
landocalrissian-modifiedyt1300lightfreighter|D|Cond::Maneuver(Blue,full);TargetSpec(Friendly,range);Step::GrantAction(Any)|Ev::ManeuverExecuted|P.13.2||
leebo|D|Mode::Must;NEW:AttackHistory;Step::Gain(Calculate)|Ev::AttackEnd;Ev::Defended|P.13.3||"wydał kalkulację w tym ataku"
leebo-swz103-sl-rebelalliance|D|Cost::Token(Calculate);TargetSpec(Enemy,range 2-3);Step::Lock(Acquire)|Phase(Engagement,End)|P.13.2||
leevantenza|D|Cond::EvAction(BarrelRoll/Boost);Step::GrantAction(Evade,Red)|Ev::ActionPerformed|14||
leiaorgana|D|Cond::Maneuver(Red,full);Cost::Force;Step::Choose;Step::Gain;Step::Recover|Ev::ManeuverExecuted|P.13.1|W0|próbka P-D14
lieutenantblount|D|Cond::Attack(Primary);NEW:CondCount;Step::AttackDiceMod|Window::BeforeAttackRoll|P.13.3||
lieutenanthebsly-battleoverendor|D|Step::GrantAction(Boost,Red,even_stressed)|Ev::Defended|14||
lieutenantkarsabi|D|Cond::EvToken(Disarm);Cond::Stressed;Step::Gain(Stress);Step::Remove(Disarm)|Ev::TokenGained|P.13.1|W0|wpis w abilities.json
lieutenantkarsabi-ssl|D|Mode::Must;Cond::EvAction(Reload);NEW:EvCard;Step::Recover(ChargeOf)|Ev::ActionPerformed|P.13.2||karta wybrana w akcji Reload
lieutenantkestal|D|Cost::Token(Focus);Step::DiceCancel(Blank/Focus wszystkie)|Window::ModifyDefenseDice|P.13.3||okno atakującego na kościach obrony
lieutenantlorrir|D|Passive|Hook::BarrelRollTemplate(etap 14)|14||
lieutenantsai|D|Cond::EvAction;NEW:GrantEvAction;Step::GrantAction|Ev::Coordinated|P.13.2||akcja wykonana przez koordynowany statek (może być ruchem)
lowhhrick|D|Cost::Token(Reinforce);Step::Gain(Ev,Evade)|Ev::AttackDeclared|P.13.3||podmiot Friendly w zasięgu 0-1 jako obrońca
lukeskywalker|D|Step::Recover(Force)|Ev::AttackDeclared|P.13.3||wpis w abilities.json (W0 nie: etap P.13.3)
luminaraunduli|D|Cond::Not(InArc Bullseye);Cost::Force;Step::Choose;Step::DiceChange|Window::ModifyAttackDice|P.13.3||okno przyjaznego obrońcy na kościach ataku
lyttandree|D|Cond::InArc(Left/Right of Defender);Step::DiceReroll(1)|Window::ModifyAttackDice|P.13.3||okno przyjaznego atakującego
maarekstele|S||Ev::DamageCardDealt|P.13.5|W8|dobranie 3 kart uszkodzeń, wybór 1, odrzucenie reszty: operacja na talii z informacją ukrytą
macewindu|D|Mode::Must;Cond::Maneuver(Red,full);Step::Recover(Force)|Ev::ManeuverExecuted|P.13.1||
magnatolvan|D|Passive;Cond::HasToken(Stress Le 2);Step::GrantAction(białe)|Hook::ActWhileStressed;Ev::TokenGained|P.13.4||wątpliwe: "white action" to filtr koloru, a GrantAction.color ustawia kolor
magvayarro|D|Mode::Must;Step::Timed;NEW:Hook::RerollLimit|Ev::AttackDeclared|P.13.4||Timed na atakującym przyjaznego obrońcy
majormianda-battleoverendor|D|TargetSpec(Friendly small,count 0-2);Step::ForEach;Step::GrantAction(BarrelRoll/Boost,Red)|Phase(End,During)|14||
majorrhymer|S||Window::BeforeAttackRoll|P.13.5|W8|zmiana wymagania zasięgu broni (legalność deklaracji ataku), 1 karta
majorrhymer-swz98|D|Mode::Must;Cond::Attack(Torpedo,bullseye);Step::DiceChange(Focus->Crit)|Window::ModifyAttackDice|P.13.3||
majorvermeil|D|Cond::HasToken(Defender,Color Green Eq 0);Step::Choose;Step::DiceChange|Window::ModifyAttackDice|P.13.3||
majorvynder|D|Passive;Cond::HasToken(Disarm)|Hook::DefenseDice|P.13.4||
majorvynder-ssl|D|Cond::Attack(Missile);Step::BonusAttack(Slot Cannon);NEW:BonusAttackCond;Step::DiceChange|Ev::AttackEnd;Window::ModifyAttackDice|P.13.3||"podczas tego ataku dodatkowego"
matchstick|D|Cond::Attack(Primary/Turret);Num::Tokens(Color Red);Step::DiceReroll|Window::ModifyAttackDice|P.13.3||
maulermithel|D|Passive;Cond::Attack(range 1)|Hook::AttackDice|P.13.4||
maulermithel-battleofyavin|D|Passive;Cond::Attack(Primary);NEW:CondCount;NEW:ShipName|Hook::AttackDice|P.13.4||
mausmonare-battleoverendor|D|Mode::Must;Cond::EvAction(Evade);Step::Gain(Calculate)|Ev::ActionPerformed|P.13.1||
mirandadoni|D|Cond::Attack(Primary);Step::Choose;Cost::Shield;Cond::Counter(Shield);Step::AttackDiceMod;Step::Recover(Shield)|Window::BeforeAttackRoll|P.13.3||
moffgideon|D|Cond::Side;Cond::Range;Cost::Charge;TargetSpec(from Defender);Step::AttackFlag(NoDefenseMods);Step::Gain(Strain)|Window::BeforeAttackRoll|P.13.3|W0|próbka P-D14
mornakee|D|Cost::Charge;Step::Choose;Step::Remove;Step::Gain(ReinforceFore/Aft);NEW:KeepTokenEndPhase|Phase(End,During)|P.13.4||odwrócenie żetonu zamiast zdjęcia w fazie końca; wpis w abilities.json (W0 nie: NEW)
naboohandmaiden|D|Mode::Must;TargetSpec(Friendly,other);Step::Condition(Assign decoyed)|When::Setup|P.13.2||
nashwindrider|S|Cost::Charge|Ev::ShipDestroyed|P.13.5|W8|zniszczony statek, który jeszcze nie strzelał, atakuje przy bieżącej inicjatywie (kolejka walki i usuwanie)
netrempollard|D|Cond::EvAction(BarrelRoll);TargetSpec(Friendly,not stressed,range);Step::Gain(Stress);Step::Rotate(180, etap 14)|Ev::ActionPerformed|14||"after you barrel roll" obejmuje też beczkę poza akcją
nightbeast|D|Cond::Maneuver(Blue,full);Step::GrantAction(Focus)|Ev::ManeuverExecuted|P.13.2||
norrawexley|D|Mode::Must;NEW:CondCount;Step::DiceAdd(Evade)|Window::ModifyDefenseDice|P.13.3||
obiwankenobi|D|Cond::EvToken(Focus);Cost::Force;Step::Gain(Ev,Focus)|Ev::TokenSpent|P.13.1||podmiot Friendly w zasięgu 0-2
obiwankenobi-eta2actis|D|NEW:ShipName;NEW:CondCount;Cost::Force;Step::Gain(Ev,Focus)|Ev::ManeuverExecuted|P.13.1||
obiwankenobi-siegeofcoruscant|D|NEW:ShipName;NEW:CondCount;Cost::Force;Step::GrantAction(Ev,Boost)|Ev::ManeuverExecuted|14||
oddball|D|Cond::Maneuver(Red,full);NEW:EvActionColor;NEW:CondCount;TargetSpec(Enemy,arc Bullseye);Step::Lock(Acquire)|Ev::ManeuverExecuted;Ev::ActionPerformed|P.13.2||
oddball-btlbywing|D|Cond::Maneuver(Red);NEW:EvActionColor;NEW:CondCount;TargetSpec(Enemy,arc Bullseye);Step::Lock(Acquire)|Ev::ManeuverExecuted;Ev::ActionPerformed|P.13.2||
oddball-siegeofcoruscant|D|Cond::Maneuver(Red,full);NEW:EvActionColor;TargetSpec(Friendly,range);TargetSpec(Enemy,range);Step::Lock(Acquire)|Ev::ManeuverExecuted;Ev::ActionPerformed|P.13.2||
padmeamidala|S||Window::ModifyAttackDice;Window::ModifyDefenseDice|P.13.5|W8|wróg w łuku może zmodyfikować tylko 1 wynik [Focus]: reguła modyfikacji per wynik, spoza haków, 1 karta
plokoon|D|Cost::Force;TargetSpec(Friendly,other,range);Step::Choose;Step::Transfer(Green/Orange)|Phase(Engagement,Start)|P.13.1||
popskrail|D|Cond::Maneuver(White,full);TargetSpec(Friendly,range);Step::GrantAction(Focus)|Ev::ManeuverExecuted|P.13.2||
popskrail-battleofyavin|D|Cond::Attack(Turret);Step::DiceReroll(2)|Window::ModifyAttackDice|P.13.3||
puresabacc|D|NEW:NumShipStat;Step::AttackDiceMod|Window::BeforeAttackRoll|P.13.3||liczba kart uszkodzeń
quinlanvos-legendsandrelics|D|Cond::EvAction(BarrelRoll/Boost);TargetSpec(Any,arc Bullseye);Step::Lock(Acquire)|Ev::ActionPerformed|14||
r2d2|D|Mode::Must;NEW:CondCount;Step::Gain(Calculate)|Phase(Engagement,Start)|P.13.1||
rampage|D|Cond::Maneuver(speed 3-4);TargetSpec(Any,arc Turret,range);Step::If(Damaged);Step::Gain(Strain)|Ev::ManeuverExecuted|P.13.1||
rearadmiralchiraneau|D|Cond::HasToken(ReinforceFore/Aft);Cond::InArc(FullFront/FullRear);Step::DiceChange(Focus->Crit)|Window::ModifyAttackDice|P.13.3||
redline|D|Passive;Step::Lock(Acquire)|Ev::ActionPerformed;NEW:Hook::MaxLocks|P.13.4||
rexlerbrath|D|Mode::Must;Cond::Attack(hit);Cond::HasToken(Evade);Step::Expose(Defender)|Ev::AttackEnd|P.13.3||
ricolie|D|Passive;NEW:RevealedManeuver;Cond::Attack(Primary)|Hook::AttackDice;Hook::DefenseDice|P.13.4||
roarkgarnet|D|TargetSpec(Any,arc Firing);Step::Timed(7)|Phase(Engagement,Start);Hook::EngageInitiative|P.13.4||
sabinewren|D|Step::GrantAction(BarrelRoll/Boost)|Window::BeforeActivate|14||
sabinewren-rz1awing|D|Cond::Attack(range 1);Cond::InArc(Front);Step::Choose;Step::DiceChange|Window::ModifyAttackDice;Window::ModifyDefenseDice|P.13.3||"dowolny wynik": DiceChange z jednym from (kilka opcji)
saeseetiin|D|Cost::Force;NEW:SetDial|Ev::DialRevealed|14||ustawienie tarczy innego statku (podmiot Friendly w zasięgu 0-2)
sapphire2-battleoverendor|D|Passive;Cond::HasToken(Focus)|Hook::DefenseDice|P.13.4||
sawgerrera|D|Cond::Damaged(Attacker);Step::DiceReroll(1)|Window::ModifyAttackDice|P.13.3||okno przyjaznego atakującego
scimitar1-battleoverendor|D|Cost::Charge;Step::Lock(Acquire on EvOther)|Ev::AttackEnd|P.13.2||podmiot Friendly w zasięgu 0-3
scimitar3-battleoverendor|D|Cost::Charge;Step::GrantAction(Boost)|Ev::DeviceDropped|14|W7|
scourgeskutu|D|Passive;Cond::Attack(bullseye)|Hook::AttackDice|P.13.4||
scythe6-battleoverendor|D|Passive;Cond::Attack(range 1-2)|Hook::AttackDice|P.13.4||
secondsister|D|Cond::Attack(hit);Cost::Force(2);Step::DiceChange(Hit->Crit wszystkie)|NEW:Window::AfterNeutralize|P.13.3||
seventhsister|D|Cond::Attack(Primary);Cost::Force(2);Step::DiceCancel(Evade)|Window::ModifyDefenseDice|P.13.3||okno atakującego przed neutralizacją
seynmarana|D|Cost::DieResult(Crit);NEW:DealCard;Step::AttackFlag(CancelAllResults)|Window::ModifyAttackDice|P.13.3||zakryta karta bez tarcz
shaakti|D|Step::ChooseShips(count 0..Force);NEW:CostNum;Step::ForEach;Step::Timed;NEW:KeepTokenEndPhase|Phase(End,Start)|P.13.4||
shaakti-siegeofcoruscant|D|Step::GrantAction(Coordinate,Purple,even_stressed);NEW:ShipName;Step::Perform(Coordinate)|Phase(End,Start);Ev::Coordinated|P.13.2||
sharabey|D|Cost::LockOn;Step::DiceAdd(Focus)|Window::ModifyAttackDice;Window::ModifyDefenseDice|P.13.3||
sicko|D|Cond::Maneuver(bearing);Step::Condition(Assign sickeningmaneuver)|Ev::ManeuverExecuted|P.13.2||maneuver_options karty stanu zostają w abilities.json
sigma4-battleofyavin|D|Cond::EvAction(BarrelRoll);Cost::Charge;Step::GrantAction(Boost)|Ev::ActionPerformed|14||
sigma5-battleofyavin|D|Cond::Attack(hit);Cost::Charge;Step::GrantAction(Evade)|Ev::AttackEnd|P.13.3||
sigma6-battleofyavin|D|Cond::Maneuver(speed 3-5,full);Cost::Charge;Step::GrantAction(SLAM)|Ev::ManeuverExecuted|14||
sigma7-battleofyavin|D|Cost::Charge;TargetSpec(Enemy,range 0-1);Step::Lock(Acquire)|Phase(System,During)|P.13.2||
sinker|D|Cond::InArc(Left/Right);Cond::Attack(Primary);Step::DiceReroll(1)|Window::ModifyAttackDice|P.13.3||okno przyjaznego atakującego
slammer|D|Cond::Maneuver(full);Cost::Charge(2);Step::GrantAction(SLAM,even_stressed)|Ev::ManeuverExecuted|14||
slider|D|NEW:ManeuverOption;Cost::Charge(2)|Ev::DialRevealed|14||maneuver_options w abilities.json bez kosztu
soontirfel|D|Mode::Must;NEW:CondCount;Step::Gain(Focus)|Phase(Engagement,Start)|P.13.1||
soontirfel-battleoverendor|D|Cost::Charge;Step::Gain(Deplete);Step::Move(BarrelRoll/Boost, etap 14)|Ev::AttackEnd|14||ruch poza akcją
stub|D|Passive;NEW:RevealedManeuver;Cond::Attack(Primary)|Hook::AttackDice;Hook::DefenseDice|P.13.4||parzystość prędkości
swoop|D|Cond::Size;Cond::Maneuver(speed 3-4,full);Step::GrantAction(Ev,Boost,Red)|Ev::ManeuverExecuted|14||
tennumb|D|Cost::Token(Stress);Step::Choose;Step::DiceChange(Focus wszystkie)|Window::ModifyAttackDice;Window::ModifyDefenseDice|P.13.3||
thanekyrell|S|Cost::DieResult|Window::ModifyAttackDice|P.13.5|W8|podgląd zakrytych kart uszkodzeń obrońcy i wybór jednej do odsłonięcia (informacja ukryta)
tomaxbren|D|Cond::EvAction(Reload);Step::ChooseCard(Talent,BelowMax);Step::Recover(ChargeOf)|Ev::ActionPerformed|P.13.1||
tomaxbren-swz98|D|Cond::EvAction(BarrelRoll);Cost::Charge(2);Step::Gain(Focus)|Ev::ActionPerformed|14||
tucker|D|Cond::InArc(Front,Defender);Step::GrantAction(Focus)|Ev::AttackEnd|P.13.2||podmiot Friendly w zasięgu 1-2
turrphennir|D|Step::GrantAction(BarrelRoll/Boost,even_stressed)|Ev::AttackEnd|14||
tychocelchu|D|Passive;Cond::HasToken(Stress Le 2)|Hook::ActWhileStressed|P.13.4||
tychocelchu-battleoverendor|S|Passive|Hook|P.13.5|W8|atak [Missile] mimo rozbrojenia i limit 4 kości: dwie reguły spoza haków, 1 karta
ursawren-legendsandrelics|D|NEW:CondCount;Step::Choose;Step::Gain(ReinforceFore/Aft)|Ev::LockAcquired|P.13.2||
vagabond|D|Cond::Stressed;Step::Drop(etap 14)|NEW:Ev::AileronsMoved|14|W7|
valenrudor|D|Step::GrantAction(Any)|Ev::Defended|P.13.2||podmiot Friendly w zasięgu 0-1
vedfoslo|D|maneuver_options(istniejące)|Ev::DialRevealed|P.13.1|W0|działa dziś przez maneuver_options w abilities.json; programu nie trzeba
vizier|S|Step::GrantAction(Coordinate)|NEW:Ev::AileronsMoved|14|W8|koordynacja po ruchu lotkami i pominięcie kroku akcji (zmiana przebiegu aktywacji), 1 karta
vultskerris|D|When::Action;Step::Gain(Strain);Step::Recover(Charge);Cost::Charge;Step::GrantAction(Any)|Window::BeforeEngage|P.13.2|W0|próbka P-D14
wampa|D|Cost::Charge;Step::AttackDiceMod;Mode::Must;Step::Lose(Charge)|Window::BeforeAttackRoll;Ev::Defended|P.13.3||
warthog|S||Ev::ShipDestroyed|P.13.5|W8|zniszczony statek zostaje na stole do końca fazy walki (zmiana zasady usuwania)
wedgeantilles|D|Mode::Must;Step::DefenseDiceMod(-1)|Window::BeforeAttackRoll|P.13.3||
wedgeantilles-battleofyavin|D|Mode::Must;Cond::Attack(Primary);NEW:CondCount;Step::DefenseDiceMod(-1)|Window::BeforeAttackRoll|P.13.3||
wedgeantilles-battleoverendor|D|Mode::Must;Cond::Attack(hit);Step::Gain(Focus)|Ev::AttackEnd|P.13.3||
wedgeantilles-rz1awing|D|Mode::Must;Cond::Attack(Primary);Cond::InArc(Front);Step::DefenseDiceMod(-1)|Window::BeforeAttackRoll|P.13.3||
wesjanson|D|Cost::Charge;Step::Gain(Jam)|Ev::AttackEnd;Ev::Defended|P.13.1||
whisper|D|Mode::Must;Cond::Attack(hit);Step::Gain(Evade)|Ev::AttackEnd|P.13.3||
whisper-ssl|D|Cost::Charge;Step::GrantAction(Cloak)|Ev::AttackEnd|P.13.2||
wilhufftarkin|D|NEW:ObjectTarget;TargetSpec(Friendly,other,range);Step::Lock(Acquire)|Phase(System,During)|13||namierzony obiekt może być przeszkodą
wolffe|D|Cond::Attack(Primary);Cond::InArc(Front/Rear);Cost::Charge;Step::DiceReroll;Step::Recover(Charge);Step::AttackDiceMod|Window::ModifyAttackDice;Window::BeforeAttackRoll|P.13.3||
wolffe-siegeofcoruscant|D|Cond::Attack(Primary);Cond::InArc(Front/Rear);Cost::Charge;Step::DiceReroll;Step::Recover(Charge);Step::AttackDiceMod|Window::ModifyAttackDice;Window::BeforeAttackRoll|P.13.3||
wullffwarro|D|Cond::Attack(Primary);Cond::Damaged;Step::AttackDiceMod|Window::BeforeAttackRoll|P.13.3||
yendor-battleoverendor|D|Cond::Attack(Primary);Step::Gain(Strain);NEW:RerollFace;Step::DiceReroll|Window::ModifyAttackDice|P.13.3||
yoda|D|Cost::Force;Step::Recover(Ev,Force)|NEW:Ev::ForceSpent|P.13.1||podmiot Friendly other w zasięgu 0-3
yricaquell|D|Cond::Maneuver(full);TargetSpec(Enemy,arc Bullseye);Step::Lock(Acquire)|Ev::ManeuverExecuted|P.13.2||
zeborrelios|S|Passive|Hook|P.13.5|W8|kolejność neutralizacji (kryty przed trafieniami): reguła kroku neutralizacji, 1 karta
zertikstrom|D|TargetSpec(Enemy z twoim namierzeniem);Cost::LockOn;Step::Expose|Phase(End,During)|P.13.2||
"""

ETAP_FALA = {"P.13.1": "W1", "P.13.2": "W2", "P.13.3": "W3", "P.13.4": "W4", "P.13.5": "W8",
             "13": "W5", "14": "W6", "15": "W9"}


def parse_table():
    out = {}
    for line in TABLE.strip().splitlines():
        parts = line.split("|")
        assert len(parts) == 7, line
        xws, klasa, potrzeby, zdarzenia, etap, fala, uwaga = parts
        assert klasa in ("D", "S", "N"), line
        assert etap in ETAP_FALA, line
        if not fala:
            fala = "W8" if klasa == "S" and etap != "15" else ETAP_FALA[etap]
        assert xws not in out, xws
        out[xws] = (klasa, potrzeby, zdarzenia, etap, fala, uwaga)
    return out


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    table = parse_table()
    raw = open(CSV, encoding="utf-8", newline="").read()
    rows = list(csv.DictReader(io.StringIO(raw, newline="")))
    fields = list(rows[0].keys())
    seen = set()
    for r in rows:
        base_uwaga = r["uwaga"].split(MARK)[0]
        if r["uwaga"].startswith(MARK.lstrip(" ;")):
            base_uwaga = ""
        r["uwaga"] = base_uwaga
        if r["same_as"]:
            continue
        if not r["tekst"]:
            r.update(klasa="N", potrzeby="", zdarzenia="", etap_silnika="", fala="")
            r["uwaga"] = (base_uwaga + MARK if base_uwaga else "klasyfikacja: ") + "N: brak zdolności pilota"
            continue
        if r["xws"] not in table:
            raise SystemExit(f"brak klasyfikacji: {r['xws']}")
        seen.add(r["xws"])
        klasa, potrzeby, zdarzenia, etap, fala, uwaga = table[r["xws"]]
        r.update(klasa=klasa, potrzeby=potrzeby, zdarzenia=zdarzenia, etap_silnika=etap, fala=fala)
        if uwaga:
            note = (f"{klasa}: " if klasa in ("S", "N") else "") + uwaga
            r["uwaga"] = (base_uwaga + MARK if base_uwaga else "klasyfikacja: ") + note
    extra = set(table) - seen
    if extra:
        raise SystemExit(f"wpisy bez wiersza: {sorted(extra)}")
    o = io.StringIO(newline="")
    w = csv.DictWriter(o, fieldnames=fields, lineterminator="\n")
    w.writeheader()
    w.writerows(rows)
    open(CSV, "w", encoding="utf-8", newline="").write(o.getvalue())

    # Próbki RON: 15 kart D spoza P.11 i spoza próbek P-D14 (ziarno stałe).
    p_d14 = {"garvendreis", "leiaorgana", "captainkagi", "vultskerris", "corranhorn", "jekporkins", "moffgideon"}
    pool = sorted(r["xws"] for r in rows if r["klasa"] == "D" and not r["same_as"]
                  and not r["uwaga"].startswith("P.11") and r["xws"] not in p_d14)
    pick = sorted(random.Random(140).sample(pool, 15))
    print("probki:", " ".join(pick))


if __name__ == "__main__":
    main()
