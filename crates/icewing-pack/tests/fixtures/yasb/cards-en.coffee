# Syntetyczna fikstura w układzie cards-en.coffee YASB (wymyślone teksty).
exportObj.translations.English =
    ui:
        about: """
                    <p>XWA Version: 50P-2.1.1
                    </p>
        """

exportObj.cardLoaders.English = () ->
    pilot_translations =
        "Ace One":
           display_name: """Ace One"""
           text: """YASB text that must not replace xwing-data2."""
        "Nova Pilot (XWA)":
           display_name: """Nova Pilot"""
           text: """Spend 1 %FORCE%.%LINEBREAK%Then <strong>boost</strong>."""
        "Veteran":
           display_name: """Veteran"""
           text: """<i class = flavor_text>An invented veteran.</i>"""
        "Gizmo Pilot":
           display_name: """Gizmo Pilot"""
           text: """After you perform a %BOOST% action, gain 1 %CHARGE%."""
    upgrade_translations =
        "Flux Capacitor":
           display_name: """Flux Capacitor"""
           text: """While you defend, roll 1 additional %EVADE% die."""
        "Gear Box (BoY)":
           display_name: """Gear Box"""
           text: """After you boost, gain 1 %CHARGE%."""
        "Twin Box (BoY)":
           display_name: """Twin Box"""
           text: """While you defend, you may spend 1 %CHARGE%."""
        "Dup Thing (Rebel)":
           display_name: """Dup Thing"""
           text: """Invented duplicate key."""
        "Rotor Fin":
           display_name: """Spin Vane"""
           text: """Aliased by hand."""
    condition_translations =
        "Fixture Mark":
           text: """Invented condition."""
    chassis_translations =
        "Fixture Chassis":
           display_name: "Fixture Chassis"
           text: """Before you engage, you may perform a %FOCUS% action."""
