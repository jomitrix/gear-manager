#!/bin/bash
set -e

PKG_RULE="/usr/lib/udev/rules.d/70-gear-manager.rules"
LOCAL_RULE="70-gear-manager.rules"
ETC_RULE="/etc/udev/rules.d/70-gear-manager.rules"

echo "=== Installazione / Verifica Regole udev per Gear Manager ==="
echo "Periferiche supportate: Logitech G515 TKL, Razer DeathAdder V3 HS, Razer BlackShark V2 HS"

run_root() {
    if [ "$(id -u)" -eq 0 ]; then
        "$@"
    elif command -v pkexec >/dev/null 2>&1 && [ -z "$PS1" ]; then
        pkexec "$@"
    elif command -v sudo >/dev/null 2>&1; then
        sudo "$@"
    else
        echo "Errore: 'sudo' o 'pkexec' necessari per gestire le regole udev."
        exit 1
    fi
}

if [ -f "$PKG_RULE" ]; then
    # Package-managed rule exists: remove any stale manual override in /etc/udev/rules.d
    if [ -f "$ETC_RULE" ]; then
        echo "Rimozione vecchia copia manuale $ETC_RULE (sostituita da $PKG_RULE)..."
        run_root rm -f "$ETC_RULE"
    fi
    echo "Ricarica regole udev di sistema ($PKG_RULE)..."
    run_root udevadm control --reload-rules
    run_root udevadm trigger --subsystem-match=hidraw --subsystem-match=input
elif [ -f "$LOCAL_RULE" ]; then
    echo "Copia del file di regole $LOCAL_RULE in $ETC_RULE..."
    run_root cp "$LOCAL_RULE" "$ETC_RULE"
    run_root udevadm control --reload-rules
    run_root udevadm trigger --subsystem-match=hidraw --subsystem-match=input
else
    echo "Errore: File 70-gear-manager.rules non trovato né in $PKG_RULE né nella cartella corrente."
    exit 1
fi

echo "✅ Regole udev verificate e attivate con successo!"
