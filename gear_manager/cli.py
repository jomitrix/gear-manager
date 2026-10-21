"""Unified command-line interface (gear-ctl) for Gear Manager."""

import argparse
import json
import os
import shutil
import subprocess
import sys
from typing import Optional

from .config import load_config, save_config
from .constants import COLOR_PRESETS, WAVE_DIRECTIONS
from .devices.logitech_g515 import hex_to_rgb
from .manager import DeviceManager


def cmd_status(args, mgr: DeviceManager):
    """Show detailed status of all devices."""
    mgr.refresh_all()
    print("=" * 66)
    print("  ⚡ Gear Manager — Stato Periferiche (Mouse, Tastiera, Cuffie)")
    print("=" * 66)

    all_devs = mgr.get_all_devices()
    for i, dev in enumerate(all_devs, 1):
        bat = dev.get_battery()
        managed_str = "✅ Gestito" if dev.is_managed else "⚪ Disattivato dall'utente"
        online_str = "🟢 Online" if dev.is_online else "⚪ Standby / Spento" if dev.is_connected else "🔴 Disconnesso"

        print(f"\n{dev.icon} Periferica #{i}: {dev.name}")
        print(f"  • Tipo:             {dev.device_type.label}")
        print(f"  • Stato:            {online_str}")
        print(f"  • Connessione:      {dev.connection_info}")
        print(f"  • Batteria:         {bat.display_text}")
        print(f"  • Monitoraggio:     {managed_str}")

        if dev.device_id == "logitech_g515":
            cfg = mgr.config.get("g515", {})
            print(f"  • Config LED:       {cfg.get('effect', 'static')} ({cfg.get('color', '#00B8FC')}, {cfg.get('brightness', 100)}%)")
        elif dev.device_id == "razer_deathadder" and dev.is_connected:
            try:
                dpi = dev.get_dpi()
                poll = dev.get_poll_rate()
                print(f"  • Risoluzione DPI:  {dpi[0]} DPI")
                print(f"  • Polling Rate:     {poll} Hz")
            except Exception:
                pass
        elif dev.device_id == "razer_blackshark" and hasattr(dev, "get_audio_info"):
            audio = dev.get_audio_info()
            if audio.get("volume") is not None:
                mute_str = " (MUTATO)" if audio.get("mic_muted") else ""
                print(f"  • Volume Audio:     {audio['volume']}%{mute_str}")

    print("\n" + "=" * 66)
    return 0


def cmd_battery(args, mgr: DeviceManager):
    """Print battery summary in plain text or JSON format."""
    mgr.refresh_all()
    if args.json:
        data = mgr.get_summary_dict()
        print(json.dumps(data, indent=2))
        return 0

    # Human-readable format
    parts = []
    for dev in mgr.get_managed_devices():
        bat = dev.get_battery()
        short_name = dev.name.replace("Logitech ", "").replace("Razer ", "")
        parts.append(f"{dev.icon} {short_name}: {bat.display_text}")
    print(" | ".join(parts) if parts else "Nessuna periferica monitorata.")
    return 0


def cmd_list(args, mgr: DeviceManager):
    """List available devices and toggle states."""
    print("Periferiche rilevate:")
    for dev in mgr.get_all_devices():
        managed_sym = "[X]" if dev.is_managed else "[ ]"
        print(f"  {managed_sym} {dev.icon} {dev.device_id:<18} - {dev.name} ({dev.connection_info})")
    print("\nPer attivare/disattivare il monitoraggio di un dispositivo, usa:")
    print("  gear-ctl manage <device_id> on|off")
    return 0


def cmd_manage(args, mgr: DeviceManager):
    """Enable or disable management of a peripheral."""
    dev_id = args.device_id.lower().strip()
    enable = args.state.lower().strip() in ("on", "1", "true", "enable", "attiva")
    if dev_id not in mgr.devices:
        print(f"❌ Periferica '{dev_id}' non trovata. Usa 'gear-ctl list' per vedere gli ID validi.")
        return 1

    mgr.set_device_managed(dev_id, enable)
    state_str = "attivato" if enable else "disattivato"
    print(f"✅ Monitoraggio per {mgr.devices[dev_id].name} {state_str}.")
    return 0


# --- Keyboard Subcommands (G515) ---

def cmd_keyboard(args, mgr: DeviceManager):
    k_dev = mgr.get_device("logitech_g515")
    if not k_dev or not k_dev.is_connected:
        print("❌ Tastiera Logitech G515 non rilevata o non accessibile.")
        return 1

    cfg = mgr.config.get("g515", {})

    if args.action == "color":
        color = args.value.strip()
        if color.lower() in COLOR_PRESETS:
            color = COLOR_PRESETS[color.lower()]
        elif not color.startswith("#"):
            color = "#" + color
        hex_to_rgb(color)
        bri = args.brightness if args.brightness is not None else cfg.get("brightness", 100)
        k_dev.apply_effect("static", color_hex=color, brightness=bri)
        cfg["effect"] = "static"
        cfg["color"] = color
        cfg["brightness"] = bri
        mgr.config["g515"] = cfg
        save_config(mgr.config)
        print(f"✨ Colore G515 impostato a {color} ({bri}%)")

    elif args.action == "brightness":
        bri = max(0, min(100, int(args.value)))
        eff = cfg.get("effect", "static")
        col = cfg.get("color", "#00B8FC")
        spd = cfg.get("speed", 5)
        dirc = cfg.get("direction", "Da Sinistra a Destra")
        k_dev.apply_effect(eff, color_hex=col, brightness=bri, speed=spd, direction=dirc)
        cfg["brightness"] = bri
        mgr.config["g515"] = cfg
        save_config(mgr.config)
        print(f"💡 Luminosità G515 regolata a {bri}%")

    elif args.action == "effect":
        eff = args.value.lower().strip() if args.value else "static"
        col = args.color or cfg.get("color", "#00B8FC")
        if col.lower() in COLOR_PRESETS:
            col = COLOR_PRESETS[col.lower()]
        elif not col.startswith("#"):
            col = "#" + col
        bri = args.brightness if args.brightness is not None else cfg.get("brightness", 100)
        spd = args.speed if args.speed is not None else cfg.get("speed", 5)
        dirc = args.direction or cfg.get("direction", "Da Sinistra a Destra")

        k_dev.apply_effect(eff, color_hex=col, brightness=bri, speed=spd, direction=dirc)
        cfg["effect"] = eff
        cfg["color"] = col
        cfg["brightness"] = bri
        cfg["speed"] = spd
        cfg["direction"] = dirc
        mgr.config["g515"] = cfg
        save_config(mgr.config)
        print(f"✨ Effetto G515 impostato su '{eff}' (Colore: {col}, Luminosità: {bri}%, Velocità: {spd}, Direzione: {dirc})")

    elif args.action == "off":
        k_dev.apply_effect("off")
        cfg["effect"] = "off"
        mgr.config["g515"] = cfg
        save_config(mgr.config)
        print("🌑 Illuminazione G515 disattivata.")

    return 0


# --- Mouse Subcommands (DeathAdder) ---

def cmd_mouse(args, mgr: DeviceManager):
    m_dev = mgr.get_device("razer_deathadder")
    if not m_dev or not m_dev.is_connected:
        print("❌ Mouse Razer DeathAdder V3 non rilevato.")
        return 1

    action = getattr(args, "action", None)
    val = getattr(args, "value", None)
    dpi = getattr(args, "dpi", None)
    poll = getattr(args, "poll", None)

    if action == "dpi" and val is not None:
        dpi = int(val)
    elif action == "pollrate" and val is not None:
        poll = int(val)

    if dpi is None and poll is None:
        print("Specifica un valore per i DPI o polling rate: gear-ctl mouse dpi <val> oppure gear-ctl mouse --dpi <val>")
        return 1

    if dpi is not None:
        if m_dev.set_dpi(dpi):
            print(f"🎯 DPI impostati a {dpi}")
        else:
            print(f"❌ Impossibile impostare DPI a {dpi}")

    if poll is not None:
        if m_dev.set_poll_rate(poll):
            print(f"⚡ Polling rate impostato a {poll} Hz")
        else:
            print(f"❌ Impossibile impostare polling rate a {poll} Hz")

    return 0


def cmd_permissions(args, mgr: DeviceManager):
    """Install unified udev rules for all devices."""
    rule_path = "70-gear-manager.rules"
    dest_path = "/etc/udev/rules.d/70-gear-manager.rules"

    if args.install:
        print("Installazione regole udev in corso...")
        if not os.path.exists(rule_path):
            # Find in repo directory or system directory
            rule_path = "/usr/lib/udev/rules.d/70-gear-manager.rules"
            if not os.path.exists(rule_path):
                rule_path = os.path.join(os.path.dirname(__file__), "..", "70-gear-manager.rules")

        cmd = ["sudo", "cp", rule_path, dest_path]
        if shutil.which("pkexec") and not os.isatty(sys.stdin.fileno()):
            cmd = ["pkexec", "cp", rule_path, dest_path]

        try:
            subprocess.run(cmd, check=True)
            reload_cmd = ["sudo", "udevadm", "control", "--reload-rules"]
            trigger_cmd = ["sudo", "udevadm", "trigger"]
            if cmd[0] == "pkexec":
                reload_cmd[0] = "pkexec"
                trigger_cmd[0] = "pkexec"
            subprocess.run(reload_cmd, check=True)
            subprocess.run(trigger_cmd, check=True)
            print("✅ Regole udev installate con successo!")
            return 0
        except Exception as e:
            print(f"❌ Errore durante l'installazione: {e}")
            print(f"Esegui manualmente: sudo cp {rule_path} {dest_path} && sudo udevadm control --reload-rules && sudo udevadm trigger")
            return 1

    print("Verifica permessi correnti:")
    for dev in mgr.get_all_devices():
        access_str = "✅ Accessibile" if getattr(dev, "has_permission", True) else "🔒 Permessi mancanti"
        print(f"  • {dev.icon} {dev.name}: {access_str}")
    print("\nPer installare le regole ed abilitare l'accesso:")
    print("  gear-ctl permissions --install")
    return 0


def main():
    parser = argparse.ArgumentParser(
        prog="gear-ctl",
        description="Gestore unificato periferiche per Logitech G515, Razer DeathAdder V3 e Razer BlackShark V2.",
    )
    subparsers = parser.add_subparsers(dest="command", help="Comando da eseguire")

    # status
    p_status = subparsers.add_parser("status", help="Mostra lo stato di tutte le periferiche e batteria")
    p_status.set_defaults(func=cmd_status)

    # battery
    p_bat = subparsers.add_parser("battery", help="Mostra il livello di batteria di tutte le periferiche")
    p_bat.add_argument("--json", action="store_true", help="Output in formato JSON per Waybar / script")
    p_bat.set_defaults(func=cmd_battery)

    # list
    p_list = subparsers.add_parser("list", help="Elenco periferiche gestibili")
    p_list.set_defaults(func=cmd_list)

    # manage
    p_manage = subparsers.add_parser("manage", help="Attiva o disattiva il monitoraggio di un dispositivo")
    p_manage.add_argument("device_id", help="ID del dispositivo (es. logitech_g515, razer_deathadder, razer_blackshark)")
    p_manage.add_argument("state", choices=["on", "off"], help="Attiva (on) o disattiva (off)")
    p_manage.set_defaults(func=cmd_manage)

    # keyboard
    p_kbd = subparsers.add_parser("keyboard", help="Comandi tastiera G515 (colore, luminosità, effetti)")
    p_kbd.add_argument("action", choices=["color", "brightness", "effect", "off"], help="Azione da compiere")
    p_kbd.add_argument("value", nargs="?", help="Valore (es. #FF0000, 75, oppure nome effetto come 'onda', 'respiro', 'ciclo')")
    p_kbd.add_argument("-b", "--brightness", type=int, help="Luminosità (da 0 a 100)")
    p_kbd.add_argument("-c", "--color", help="Colore HEX (es. #FF0000 o 'blu')")
    p_kbd.add_argument("-s", "--speed", type=int, help="Velocità effetto (da 1 a 10)")
    p_kbd.add_argument("-d", "--direction", choices=list(WAVE_DIRECTIONS.keys()), help="Direzione onda")
    p_kbd.set_defaults(func=cmd_keyboard)

    # mouse
    p_mouse = subparsers.add_parser("mouse", help="Comandi mouse DeathAdder V3 (DPI, polling rate)")
    p_mouse.add_argument("action", nargs="?", choices=["dpi", "pollrate"], help="Azione da compiere")
    p_mouse.add_argument("value", nargs="?", help="Valore (es. 800 oppure 1000)")
    p_mouse.add_argument("--dpi", type=int, help="Imposta risoluzione DPI")
    p_mouse.add_argument("--poll", type=int, help="Imposta polling rate in Hz")
    p_mouse.set_defaults(func=cmd_mouse)

    # permissions
    p_perm = subparsers.add_parser("permissions", help="Verifica o installa regole udev")
    p_perm.add_argument("--install", action="store_true", help="Installa automaticamente le regole udev")
    p_perm.set_defaults(func=cmd_permissions)

    # Backward compatibility with g515-ctl subcommands if invoked as g515-ctl
    is_legacy_g515 = "g515-ctl" in sys.argv[0]
    if is_legacy_g515:
        # Add legacy shortcuts
        p_col = subparsers.add_parser("color", help="Imposta colore G515")
        p_col.add_argument("color", help="Codice esadecimale o nome")
        p_col.add_argument("-b", "--brightness", type=int, default=None)
        p_col.set_defaults(func=lambda args, m: cmd_keyboard(argparse.Namespace(action="color", value=args.color, brightness=args.brightness), m))

        p_bri = subparsers.add_parser("brightness", help="Regola luminosità G515")
        p_bri.add_argument("level", type=int, help="Luminosità da 0 a 100")
        p_bri.set_defaults(func=lambda args, m: cmd_keyboard(argparse.Namespace(action="brightness", value=str(args.level), brightness=None), m))

        p_off = subparsers.add_parser("off", help="Spegni G515")
        p_off.set_defaults(func=lambda args, m: cmd_keyboard(argparse.Namespace(action="off", value=None, brightness=None), m))

    args = parser.parse_args()
    if not args.command:
        parser.print_help()
        sys.exit(0)

    mgr = DeviceManager()
    sys.exit(args.func(args, mgr))


if __name__ == "__main__":
    main()
