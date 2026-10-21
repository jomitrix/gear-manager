#!/bin/bash
set -e

RULE_FILE="70-gear-manager.rules"
DEST_PATH="/etc/udev/rules.d/70-gear-manager.rules"

echo "=== Installazione Regole udev per Gear Manager ==="
echo "Periferiche supportate: Logitech G515 TKL, Razer DeathAdder V3 HS, Razer BlackShark V2 HS"

if [ ! -f "$RULE_FILE" ]; then
    echo "Errore: File $RULE_FILE non trovato nella cartella corrente."
    exit 1
fi

echo "Copia del file di regole in $DEST_PATH..."
if command -v pkexec >/dev/null 2>&1 && [ -z "$PS1" ]; then
    pkexec cp "$RULE_FILE" "$DEST_PATH"
    pkexec udevadm control --reload-rules
    pkexec udevadm trigger
elif command -v sudo >/dev/null 2>&1; then
    sudo cp "$RULE_FILE" "$DEST_PATH"
    sudo udevadm control --reload-rules
    sudo udevadm trigger
else
    echo "Errore: 'sudo' o 'pkexec' necessari per installare la regola in /etc/udev/rules.d/"
    exit 1
fi

echo "✅ Regole udev installate e attivate con successo!"
echo "Tutte le tue periferiche sono ora controllabili senza privilegi di root."
