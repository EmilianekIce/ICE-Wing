-- Syntetyczna fikstura w układzie PilotDb.lua modu (wymyśleni piloci).
masterPilotDB = {}
masterPilotDB[''] = {
    ['name'] = '',
    ['faction'] = 'dummy',
    ['ship_type'] = 0,
    ['initiative'] = 0,
    ['action_set'] = {}
}

masterPilotDB['aceone'] = {
    name = 'Ace One',
    faction = 'rebelalliance',
    limited = 1,
    ship_type = 'testwingmod',
    initiative = 5,
    texture = 'red',
    action_set = { 'F', 'BR' },
    keywords = { 'Testwing' }
}

masterPilotDB['rookietwo'] = {
    name = 'Rookie Two',
    faction = 'rebelalliance',
    ship_type = 'testwingmod',
    initiative = 2,
    texture = 'standard',
    action_set = { 'F', 'BR' },
    add_squad_action = { 'TL' },
    execute_options = function(list, pid)
        return {}
    end
}

-- Pilot bez punktów XWA i nieznany YASB (karta spoza XWA).
masterPilotDB['lostpilot'] = {
    name = 'Lost Pilot',
    faction = 'rebelalliance',
    ship_type = 'testwingmod',
    initiative = 1,
    texture = 'standard',
    action_set = { 'F' }
}

return masterPilotDB
