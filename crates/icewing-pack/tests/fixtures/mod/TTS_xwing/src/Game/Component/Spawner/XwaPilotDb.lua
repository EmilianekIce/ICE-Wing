-- Syntetyczna fikstura w układzie XwaPilotDb.lua modu.
xwaPilotDb = {}

xwaPilotDb['novapilot-xwa'] = {
    name = 'Nova Pilot',
    title = 'Fixture Squad',
    faction = 'rebelalliance',
    limited = 1,
    ship_type = 'testwingmod',
    initiative = 3,
    force = 1,
    shield = 2,
    texture = 'standard',
    action_set = { 'F', 'BR' },
    move_set = { 'ws1', 'bs2' },
    standardized_loadout = true,
    standardized_upgrades = {
        { name = 'Boost Coil', charge = 0 }
    }
}

return xwaPilotDb
