"""UI constants, wave directions, color presets, and fade presets for Gear Manager."""

WAVE_DIRECTIONS = [
    "Da Sinistra a Destra",
    "Da Destra a Sinistra",
    "Dal Centro all'Esterno",
    "Dall'Esterno al Centro",
    "Dall'Alto al Basso",
    "Dal Basso all'Alto",
]

BASE_COLOR_PRESETS = (
    ("#00B8FC", "Cyan Logitech"),
    ("#00FF88", "Verde Smeraldo"),
    ("#FF0055", "Magenta Neon"),
    ("#FF8800", "Arancione Ambra"),
    ("#AA00FF", "Viola Profondo"),
    ("#FFFFFF", "Bianco Puro"),
    ("#000000", "Spento / Sfondo Scuro"),
)

REACTIVE_COLOR_PRESETS = (
    ("#FF8800", "Arancione Ambra"),
    ("#FFFFFF", "Bianco Puro"),
    ("#00FF88", "Verde Smeraldo"),
    ("#00B8FC", "Cyan Logitech"),
    ("#FF0055", "Magenta Neon"),
    ("#FFD700", "Giallo Oro"),
)

# (label, fade_in_ms, hold_ms, fade_out_ms, tooltip)
FADE_PRESETS = (
    ("⚡ Scattante", 60, 150, 220, "Risposta rapida: 60ms entrata · 150ms permanenza · 220ms uscita"),
    ("✨ Bilanciata", 200, 400, 550, "Dissolvenza fluida: 200ms entrata · 400ms permanenza · 550ms uscita"),
    ("🌊 Morbida", 380, 650, 1100, "Scia lenta e morbida: 380ms entrata · 650ms permanenza · 1100ms uscita"),
)

# Ordered list of keyboard effects shown in the GUI combobox: (key, label)
KEYBOARD_EFFECTS = [
    ("static", "Statico (Colore fisso)"),
    ("reactive", "Reattivo (Al tocco del tasto)"),
    ("reactive_rainbow", "Reattivo Arcobaleno (Colore per tasto)"),
    ("ripple", "Ripple (Onda al tocco)"),
    ("heatmap", "Heatmap (Mappa termica digitazione)"),
    ("breathe", "Respiro (Breathing)"),
    ("cycle", "Ciclo Colori (Rainbow)"),
    ("wave", "Onda (Color Wave)"),
    ("off", "Spento (LED Off)"),
]

PER_KEY_EFFECTS = {"reactive", "reactive_rainbow", "ripple", "heatmap"}
