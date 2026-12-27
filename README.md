# ⚡ Gear Manager — Unified Desk Setup Controller (100% Rust)

**Gear Manager** è un'applicazione **100% Rust nativo**, unificata e ultra-leggera per **Arch Linux** (e distribuzioni Linux compatibili) progettata per gestire completamente l'intero setup di periferiche da scrivania — senza alcuna dipendenza Python:

1. ⌨️ **Tastiera:** Logitech G515 TKL Lightspeed (illuminazione RGB firmware e motore per-tasto `0x8081` a 24 FPS, batteria, risveglio automatico e protezione anti-reset profilo onboard).
2. 🖱️ **Mouse:** Razer DeathAdder V3 HyperSpeed (batteria e stato di ricarica in tempo reale, DPI, frequenza di polling via OpenRazer / sysfs / D-Bus).
3. 🎧 **Cuffie:** Razer BlackShark V2 HyperSpeed (batteria e stato di ricarica via protocollo nativo Razer 2.4G / USB-C, fallback Bluetooth via UPower, integrazione volume/mic PipeWire).

L'applicazione utilizza un'architettura **100% client/server IPC in Rust**:
- 🦀 **`gear-daemon` (Rust Nativo, zero dipendenze GUI):** Unico proprietario dell'hardware (`hidraw`, OpenRazer, PipeWire), vassoio di sistema nativo (StatusNotifierItem su D-Bus), motore LED per-tasto, profili rapidi e notifiche desktop batteria scarica. Consuma **~4–6 MB di RAM** e **0% CPU** a riposo.
- ⚡ **`gear-ctl` (Rust Nativo):** CLI istantanea per interrogare stato e batteria (anche JSON per Waybar/Polybar), cambiare profili, effetti RGB e DPI.
- 🖥️ **`gear-gui` (Rust Nativo + GTK4):** Interfaccia grafica leggera compilata in un binario separato (avvio istantaneo, zero conflitti `hidraw`), che si adatta automaticamente al tema chiaro/scuro, font e icone di sistema (KDE Plasma via `breeze-gtk`/tema GTK4, GNOME, ecc.) e libera tutta la RAM alla chiusura.

---

## 🌟 Caratteristiche Principali

### 🔋 Monitoraggio Batteria & Notifiche Desktop
- **Tooltip Istantaneo nel Vassoio di Sistema (System Tray):** Passando il cursore sopra l'icona nel tray vengono mostrati profilo attivo e percentuale esatta di batteria di tutte le periferiche gestite.
- **Notifiche Batteria Scarica:** Avviso desktop automatico (via `notify-send` / D-Bus `org.freedesktop.Notifications`) una sola volta quando una periferica scende sotto la soglia configurabile (default **20%**), con isteresi automatica (+5% o messa in carica) per evitare spam.
- **Selettore Periferiche Gestite:** Scegli con le caselle `[✓]` quali periferiche monitorare.

### 🎨 Profili Rapidi (Tastiera + Mouse)
- Profili preconfigurati pronti all'uso (**Giorno (Reattivo)**, **Gaming (Ripple)**, **Lavoro (Statico)**, **Notte (LED Off)**) più salvataggio, modifica ed eliminazione di profili personalizzati.
- Cambio profilo con **1 clic** dal sottomenu **🎨 Profili Rapidi** del System Tray, dalla barra in cima alla GUI o da CLI (`gear-ctl profile apply ...`).

### ⌨️ Logitech G515 TKL Lightspeed
- **Motore Per-Tasto Lossless (`0x8081` @ 24 FPS, gamma 2.2):**
  - **Reattivo (Echo Press):** Colore base + colore al tocco con controllo indipendente di **Dissolvenza Entrata (ms)**, **Permanenza (ms)**, **Dissolvenza Uscita (ms)**, preset rapidi (*Scattante*, *Bilanciata*, *Morbida*) e luminosità separata per base (`0–100%`, supporta sfondo spento!) e tocco (`1–100%`).
  - **Reattivo Arcobaleno:** Ogni pressione accende il tasto con un colore diverso lungo lo spettro cromatico (angolo aureo).
  - **Ripple (Onda al Tocco):** Onda circolare espansiva calcolata sulle coordinate fisiche dei tasti della G515 TKL.
  - **Heatmap (Mappa Termica):** Gradiente termico (ciano → verde → giallo → rosso) in base alla frequenza di digitazione, con velocità di raffreddamento regolabile.
- **Effetti Firmware (`0x8071`):** Statico, Respiro (Breathing), Ciclo Colori (Rainbow), Onda (Wave con velocità e 6 direzioni) e Spento.
- **Ripristino Automatico & Blocco Onboard (`0x8101`):** Disabilita l'override dei profili onboard e riapplica automaticamente l'effetto salvato quando la tastiera si risveglia dallo standby o tenta di tornare al profilo di fabbrica.

### 🖱️ Razer DeathAdder V3 HyperSpeed
- Lettura percentuale batteria e stato di ricarica tramite OpenRazer sysfs / D-Bus.
- Regolazione DPI dinamica (100 – 26.000 DPI con preset rapidi `600`, `800`, `1000`, `1200`, `1600` DPI) e frequenza di polling (`125`, `500`, `1000` Hz).

### 🎧 Razer BlackShark V2 HyperSpeed
- Scansione multi-interfaccia con lettura affidabile della percentuale di batteria e stato di ricarica tramite protocollo HID vendor Razer MediaTek (`Usage Page 0xFF14`, Report ID `0x02`, dongle 2.4G `1532:0565` e cavo USB-C `1532:056E`).
- Fallback automatico in modalità **Bluetooth** tramite `upower` / BlueZ e protezione anti-flicker su singoli timeout.
- Integrazione **PipeWire / WirePlumber** con stato volume/microfono e pulsante rapido per aprire il mixer di sistema.

---

## 🚀 Installazione su Arch Linux

### Dipendenze
- **Obbligatorie:** `gtk4`
- **Build (`makedepends`):** `cargo`
- **Opzionali (consigliate):**
  - `openrazer-daemon` — supporto completo DPI, polling rate e batteria per mouse Razer DeathAdder V3
  - `wireplumber` — monitoraggio volume e stato microfono PipeWire per le cuffie
  - `libnotify` — notifiche desktop batteria scarica (con fallback automatico su `busctl`)
  - `upower` — lettura batteria cuffie in modalità Bluetooth

### Metodo 1: Pacchetto Arch Linux (`PKGBUILD`) — Consigliato

Dalla cartella del repository:

```bash
makepkg -si
```

Dopo l'installazione, abilita e avvia il servizio utente `systemd` così `gear-daemon` parte automaticamente all'accesso:

```bash
systemctl --user daemon-reload
systemctl --user enable --now gear-daemon.service
```

Per verificare lo stato del servizio e delle periferiche:

```bash
systemctl --user status gear-daemon.service
gear-ctl status
```

Per aprire l'interfaccia grafica GTK4 nativa:

```bash
gear-gui
```
*(oppure cliccando sull'icona nel vassoio di sistema o lanciando **Gear Manager** dal menu applicazioni).*

#### Aggiornamento
```bash
git pull
makepkg -si
systemctl --user daemon-reload
systemctl --user restart gear-daemon.service
```

> **Migrazione da v2.x (solo la prima volta):**
> Se avevi vecchi file manuali udev/autostart:
> ```bash
> sudo rm -f /etc/udev/rules.d/70-gear-manager.rules
> sudo udevadm control --reload-rules && sudo udevadm trigger
> rm -f ~/.config/autostart/gear-manager.desktop
> ```

#### Disinstallazione
```bash
systemctl --user disable --now gear-daemon.service
sudo pacman -Rns gear-manager
```

### Metodo 2: Compilazione ed esecuzione da sorgente (Sviluppo)

```bash
# 1. Compila demone/CLI (senza GTK4) e GUI GTK4 nativa
cargo build --release --bin gear-manager
cargo build --release --no-default-features --features gui --bin gear-gui

# 2. Installa/verifica le regole udev (richiede sudo o pkexec)
./install-udev.sh

# 3. Avvia demone e interfaccia
./target/release/gear-manager daemon &
./target/release/gear-gui
```

---

## 💻 Utilizzo da Riga di Comando (`gear-ctl`)

### Stato, Batteria e Waybar
```bash
gear-ctl status
gear-ctl battery
gear-ctl battery --json
gear-ctl list
gear-ctl manage razer_blackshark on|off
```

### Profili Rapidi
```bash
gear-ctl profile list
gear-ctl profile apply "Gaming (Ripple)"
gear-ctl profile save "Mio Setup"
gear-ctl profile delete "Mio Setup"
```

### Tastiera Logitech G515
```bash
# Colore statico
gear-ctl keyboard color "#00B8FC" -b 80

# Effetto Reattivo con dissolvenze personalizzate e sfondo scuro (0%)
gear-ctl keyboard effect reactive -c "#00B8FC" -r "#FF8800" -b 0 -rb 100 --fade-in 120 --duration 300 --fade-out 500

# Effetto Reattivo Arcobaleno / Ripple / Heatmap
gear-ctl keyboard effect reactive_rainbow -c "#001122" -b 30 -rb 100
gear-ctl keyboard effect ripple -c "#1A0033" -r "#FF0055" -b 50 -rb 100 -s 7
gear-ctl keyboard effect heatmap -c "#000000" -b 0 -rb 100 -s 4

# Effetti firmware
gear-ctl keyboard effect breathe -c "#FF0055" -s 8
gear-ctl keyboard effect wave --direction left-to-right -s 6
gear-ctl keyboard off
```

### Mouse Razer DeathAdder V3
```bash
gear-ctl mouse dpi 1000
gear-ctl mouse pollrate 1000
```

### Log e Diagnostica
```bash
journalctl --user -u gear-daemon.service -f
```

---

## 📁 File di Configurazione

Configurazione e profili sono salvati in `~/.config/gear-manager/config.json`.

## 📄 Licenza

Distribuito sotto licenza **MIT**. Consulta [LICENSE](LICENSE).
