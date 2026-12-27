-- Syntetyczna fikstura w układzie UpgradeDb.lua modu (wymyślone ulepszenia).
masterUpgradesDB = {}

masterUpgradesDB['boostcoil'] = {
    name = 'Boost Coil',
    slot = 'Talent',
    charge = 1,
    add_action = { 'B' },
    restriction = { size = { small = true } }
}

masterUpgradesDB['spinvane'] = {
    name = 'Spin Vane',
    slot = 'Configuration',
    dual = true,
    card_back = cardBackDB['Config Dual'],
    execute_options = function(list, pid)
        return { ws2 = { [1] = 'ws2', [2] = 'wbl2' } }
    end,
    restriction = { ship = { ['testwingmod'] = true } }
}

-- Karty z wydaniem w kluczu (jak `-battleofyavin` w modzie); YASB ma je jako "(BoY)".
masterUpgradesDB['gearbox-battleofyavin'] = {
    name = 'Gear Box',
    slot = 'Talent'
}

masterUpgradesDB['twinbox-battleofyavin'] = {
    name = 'Twin Box',
    slot = 'Astromech'
}

-- Karta bez punktów XWA i nieznana YASB (jak niestandardowe karty Command modu).
masterUpgradesDB['oldcommand'] = {
    name = 'Old Command',
    slot = 'Command',
    limited = 1
}

-- Ta sama karta pod innym kluczem w modzie (overrides.json mod_keys -> boostcoil2).
masterUpgradesDB['boostcoil-mod'] = {
    name = 'Boost Coil Two',
    slot = 'Talent',
    add_action = { 'B' }
}

return masterUpgradesDB
