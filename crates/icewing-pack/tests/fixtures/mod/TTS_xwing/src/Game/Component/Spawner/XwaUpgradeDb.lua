-- Syntetyczna fikstura w układzie XwaUpgradeDb.lua modu.
xwaUpgradeDb = {}

xwaUpgradeDb['fluxcap-xwa'] = {
    name = "Flux Capacitor",
    slot = 'Modification',
    charge = 2,
    shd = 1,
    extended_width = true,
    restriction = { faction = { ['rebelalliance'] = true } }
}

return xwaUpgradeDb
