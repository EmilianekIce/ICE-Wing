# Syntetyczna fikstura w układzie cards-common.coffee YASB (wymyślone karty), dobrana do
# fikstury paczki tests\fixtures\pack.
exportObj = exports ? this

exportObj.basicCardData = ->
    ships:
        "Test Wing":
            name: "Test Wing"
            factions: [ "Rebel Alliance" ]
            attack: 2
            agility: 3
            hull: 3
            shields: 2
            actions: [
                "Focus"
                "Barrel Roll"
                "R-> Lock"
            ]
            maneuvers: [
                [ 0, 0, 0, 0, 0, 0]
                [ 0, 1, 1, 1, 0, 0]
                [ 2, 0, 2, 0, 2, 0]
                [ 0, 0, 0, 0, 0, 3]
            ]
        "Comet Wing":
            name: "Comet Wing"
            factions: [ "Rebel Alliance" ]
            base: "Medium"
            attack: 3
            agility: 1
            hull: 5
            actions: [
                "Focus"
                "Lock"
            ]
            maneuvers: [
                [ 0, 0, 3, 0, 0]
                [ 0, 2, 2, 2, 0]
                [ 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 0]
            ]
    pilotsById: [
        {
            name: "Ace One"
            id: 0
            unique: true
            faction: "Rebel Alliance"
            ship: "Test Wing"
            skill: 5
            force: 1
            points: 7
            loadout: 10
            keyword: ["Light Side"]
            slots: [
                "Talent"
                "Configuration"
                "Modification"
            ]
        }
        {
            name: "Nova Pilot (XWA)"
            id: 1
            unique: true
            xwsaddon: "xwa"
            faction: "Rebel Alliance"
            ship: "Test Wing"
            skill: 3
            force: 1
            chassis: "Fixture Chassis"
            points: 4
            loadout: 0
            slots: [
                "Talent"
                "Modification"
            ]
        }
        {
            name: "Veteran"
            id: 2
            faction: "Rebel Alliance"
            ship: "Test Wing"
            skill: 4
            charge: 2
            recurring: 1
            points: 3
            slots: [
                "Talent"
            ]
        }
        {
            name: "Comet Ace"
            id: 3
            unique: true
            faction: "Rebel Alliance"
            ship: "Comet Wing"
            skill: 4
            points: 5
            loadout: 6
            slots: [
                "Talent"
                "Crew"
            ]
            ship_override:
                hull: 6
        }
        {
            name: "Broken Key"
            id: 4
            xws: "../x"
            faction: "Rebel Alliance"
            ship: "Test Wing"
            skill: 1
        }
        {
            name: "Retired Pilot"
            id: 5
            skip: true
            faction: "Rebel Alliance"
            ship: "Test Wing"
        }
    ]
    upgradesById: [
        {
            name: "Boost Coil"
            id: 0
            slot: "Talent"
            points: 4
            charge: 1
        }
        {
            name: "Flux Capacitor"
            id: 1
            slot: "Modification"
            points: 3
            charge: 2
            modifier_func: (stats) ->
                stats.shields += 1
        }
        {
            name: "Shiny Gadget"
            id: 2
            slot: "Modification"
            faction: "Rebel Alliance"
            points: 2
        }
    ]
    conditionsById: [
        {
            name: 'Marked Target'
            id: 0
            unique: true
        }
        {
            name: 'Fresh Mark'
            id: 1
        }
    ]

exportObj.setupCommonCardData = (basic_cards) ->
    for pilot_data, i in basic_cards.pilotsById
        pilot_data.sources = []
