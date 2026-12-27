-- Syntetyczna fikstura w układzie ShipDb.lua modu (wymyślony statek).
masterShipDB = {}
masterShipDB[0] = {
    ['name'] = '',
    ['size'] = 'small',
    ['factions'] = { ['dummy'] = true },
}

masterShipDB['testwingmod'] = {
    name = 'Test Wing',
    hull = 3,
    shield = 1,
    size = 'small',
    agility = 3,
    proximity_hider = true,
    textures = {
        standard =
        'https://raw.githubusercontent.com/JohnnyCheese/TTS_X-Wing2.0/master/assets/ships-v2/small/testwing/Textures/standard.jpg',
        red =
        'https://raw.githubusercontent.com/JohnnyCheese/TTS_X-Wing2.0/master/assets/ships-v2/small/testwing/Textures/red.jpg',
    },
    factions = { ['rebelalliance'] = true },
    arcs = { fixed = { range = 3, type = { 'front' } }, turret = { main = { name = 'primary', type = { 'singleturret' } } } },
    cannon_follow_turret = 'main',
    mesh =
    'https://raw.githubusercontent.com/JohnnyCheese/TTS_X-Wing2.0/master/assets/ships-v2/small/testwing/Test%20Wing.obj',
    move_set = { 'bbl1', 'bs1', 'bbr1', 'wtl2', 'wbl2', 'ws2', 'wtr2', 'rk3' },
    keywords = { 'Testwing' },
    peg = 'testpeg',
    config = {
        States = {
            [1] = {
                Name = "Vanes (Open)",
                Model = nil,
                ZRot = 0,
                Message = " opened.",
            },
            [2] = {
                Name = "Vanes (Closed)",
                Model =
                "https://raw.githubusercontent.com/JohnnyCheese/TTS_X-Wing2.0/master/assets/ships-v2/small/testwing/closed.obj",
                ZRot = 180,
                Message = " closed.",
            }
        },
        ContextText = "Flip vanes",
        Token = "http://example.invalid/token.png"
    }
}

return masterShipDB
