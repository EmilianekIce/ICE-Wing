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
           text: """After you <strong>boost</strong>, spend 1 %FORCE%.%LINEBREAK%Then roll."""
        "Nova Pilot (XWA)":
           display_name: """Nova Pilot"""
           text: """Spend 1 %FORCE%."""
        "Veteran":
           display_name: """Veteran"""
           text: """<i class = flavor_text>A veteran from YASB.</i>"""
        "Comet Ace":
           display_name: """Comet Ace"""
           text: """While you defend, gain 1 %NEWICON%."""
        "Broken Key":
           text: """X"""
    upgrade_translations =
        "Boost Coil":
           display_name: """Boost Coil"""
           text: """YASB coil text."""
        "Flux Capacitor":
           display_name: """Flux Capacitor"""
           text: """While you defend, roll 1 additional %EVADE% die."""
        "Shiny Gadget":
           text: """Shiny."""
    condition_translations =
        "Marked Target":
           text: """YASB condition text."""
        "Fresh Mark":
           text: """A new mark."""
    chassis_translations =
        "Fixture Chassis":
           display_name: "Fixture Chassis"
           text: """Before you engage, you may perform a %FOCUS% action."""
