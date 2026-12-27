# Syntetyczna fikstura w układzie cards-common.coffee YASB (wymyślone karty).
exportObj = exports ? this

exportObj.basicCardData = ->
    ships:
        "Test Wing":
            name: "Test Wing"
            factions: [ "Rebel Alliance" ]
            attack: 2
            agility: 3
            hull: 3
            shields: 1
            actions: [
                "Focus"
                "Barrel Roll"
                "R-> Lock"
            ]
        "Gizmo Wing":
            name: "Gizmo Wing"
            factions: [ "Rebel Alliance" ]
            attack: 2
            agility: 2
            hull: 2
            shields: 0
            actions: [
                "Focus"
                "R-> Boost"
            ]
        "Hulk Barge":
            name: "Hulk Barge"
            factions: [ "Rebel Alliance" ]
            base: "Huge"
            agility: 0
            hull: 12
            shields: 4
            actions: [
                "Focus"
            ]
    pilotsById: [
        {
            name: "Ace One"
            id: 0
            unique: true
            faction: "Rebel Alliance"
            ship: "Test Wing"
            skill: 5
            points: 7
            loadout: 10
        }
        {
            name: "Nova Pilot (XWA)"
            id: 1
            xwsaddon: "xwa"
            faction: "Rebel Alliance"
            ship: "Test Wing"
            skill: 3
            force: 1
            chassis: "Fixture Chassis"
            points: 4
            loadout: 0
        }
        {
            name: "Veteran"
            id: 2
            faction: "Rebel Alliance"
            ship: "Test Wing"
            skill: 4
            charge: 2
            recurring: 1
        }
        {
            name: "Gizmo Pilot"
            id: 3
            faction: "Rebel Alliance"
            ship: "Gizmo Wing"
            skill: 1
        }
        {
            name: "Barge Captain"
            id: 5
            xwsaddon: "epicsl"
            unique: true
            faction: "Rebel Alliance"
            ship: "Hulk Barge"
            skill: 8
            points: 30
            upgrades: [
                "Barge Gun (Epic)"
                "Barge Crew"
            ]
        }
        {
            name: "Retired Pilot"
            id: 4
            skip: true
            faction: "Rebel Alliance"
            ship: "Test Wing"
        }
    ]
    upgradesById: [
        {
            name: "Flux Capacitor"
            id: 0
            slot: "Modification"
            points: 3
            applies_condition: 'Fixture Mark'.canonicalize()
            modifier_func: (stats) ->
                stats.shields += 1
        }
        {
            name: "Gear Box (BoY)"
            id: 1
            standard: true
            slot: "Talent"
        }
        {
            name: "Twin Box (BoY)"
            id: 2
            standard: true
            slot: "Sensor"
        }
        {
            name: "Dup Thing (Rebel)"
            id: 3
            slot: "Crew"
            points: 2
        }
        {
            name: "Dup Thing (AaD)"
            id: 4
            standard: true
            slot: "Crew"
        }
        {
            name: "Barge Gun (Epic)"
            id: 5
            standard: true
            slot: "Hardpoint"
        }
        {
            name: "Barge Crew"
            id: 6
            standard: true
            slot: "Crew"
        }
        {
            name: "Rotor Fin"
            id: 7
            slot: "Configuration"
            points: 1
        }
    ]
    conditionsById: [
        {
            name: 'Fixture Mark'
            id: 0
        }
    ]

exportObj.setupCommonCardData = (basic_cards) ->
    for pilot_data, i in basic_cards.pilotsById
        pilot_data.sources = []
