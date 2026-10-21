# ⚡ Gear Manager — Unified Desk Setup Controller

**Gear Manager** è un'applicazione moderna, unificata e leggera per **Arch Linux** (e distribuzioni Linux compatibili) progettata per gestire completamente l'intero setup di periferiche da scrivania:

1. ⌨️ **Tastiera:** Logitech G515 TKL Lightspeed (Illuminazione RGB, luminosità, bypass blocco onboard, batteria).
2. 🖱️ **Mouse:** Razer DeathAdder V3 HyperSpeed (Batteria in tempo reale, DPI, frequenza di polling via OpenRazer / sysfs).
3. 🎧 **Cuffie:** Razer BlackShark V2 HyperSpeed (Batteria via protocollo Razer PA, integrazione audio PipeWire).

L'applicazione è progettata secondo un'architettura **ultra-leggera e modulare**:
- 🦀 **`gear-daemon` (Rust Nativo):** Demone di background e vassoio di sistema (StatusNotifierItem su D-Bus). Consuma solo **~4-6 MB di RAM** (riduzione del 95% rispetto a PyQt6) e 0.0% di CPU. Monitora le periferiche, aggiorna il tooltip al passaggio del mouse e ripristina automaticamente i LED della G515 al risveglio dallo standby.
- ⚡ **`gear-ctl` (Rust Nativo):** CLI ultra-rapida per interrogare lo stato, la batteria (anche JSON per Waybar/Polybar) e modificare al volo colori, effetti e DPI.
- 🖥️ **`gear-gui` (PyQt6 su richiesta):** Interfaccia grafica completa che si apre su richiesta (o con un clic sulla tray icon) e, una volta chiusa, termina liberando completamente tutta la memoria Python.

---

## 🌟 Caratteristiche Principali

### 🔋 Monitoraggio Unificato della Batteria
- **Tooltip Istantaneo nel Vassoio di Sistema (System Tray):**
  Basta **passare il cursore del mouse sopra l'icona nel vassoio di sistema** per visualizzare immediatamente lo stato e la percentuale di carica di tutte le periferiche gestite:
  ```text
  ⚡ Gear Manager — Stato Periferiche
  ─────────────────────────────────
  ⌨️ G515 TKL Lightspeed  15% (In uso)
  🖱️ DeathAdder V3 HyperSpeed  88% (In uso)
  🎧 BlackShark V2 HyperSpeed  -- (Standby)
  ─────────────────────────────────
  Clicca per aprire il pannello di controllo
  ```
- **Selettore Periferiche Gestite:** Scegli direttamente con comode caselle di spunta `[✓]` dall'elenco quali periferiche vuoi gestire e monitorare nel tray.

### ⌨️ Logitech G515 TKL Lightspeed
- Regolazione luminosità (0 - 100%) con preset rapidi.
- Effetti RGB: Statico, Respiro (Breathing), Ciclo spettro, Onda (Wave con direzione configurabile), Spento.
- Tavolozza rapida di colori e selettore cromatico RGB esadecimale.
- **Simulatore visivo TKL:** Anteprima in tempo reale dell'illuminazione della tastiera nell'interfaccia.
- **Bypass blocco memoria onboard:** Disabilita automaticamente l'override del firmware per mantenere i colori personalizzati anche dopo la pressione dei tasti o lo standby.

### 🖱️ Razer DeathAdder V3 HyperSpeed
- Lettura percentuale della batteria e stato di ricarica tramite demone OpenRazer o driver sysfs.
- Regolazione DPI dinamica (100 - 26.000 DPI con preset rapidi a 400, 800, 1600, 3200, 6400).
- Configurazione frequenza di polling (125 Hz, 500 Hz, 1000 Hz).

### 🎧 Razer BlackShark V2 HyperSpeed
- Supporto al protocollo vendor Razer PA (`Usage Page 0xFF14`, Report ID `0x02`, 64 byte) per leggere il livello di carica wireless del dongle 2.4 GHz.
- Integrazione con lo stack audio **PipeWire / WirePlumber**: monitoraggio volume e stato microfono, con pulsante rapido per aprire il mixer di sistema (`pavucontrol` / impostazioni audio KDE).

---

## 🚀 Installazione su Arch Linux

### Metodo 1: Pacchetto Arch Linux (`PKGBUILD`) — Consigliato

Dalla cartella del repository:

```bash
makepkg -si
```

Questo comando:
1. Compila e installa `gear-manager` nel sistema.
2. Fornisce e sostituisce retrocompatibilmente `g515-manager`.
3. Installa gli eseguibili nativi in Rust `/usr/bin/gear-daemon`, `/usr/bin/gear-ctl`, `/usr/bin/g515-ctl` e l'interfaccia `/usr/bin/gear-gui` (`/usr/bin/g515-gui`).
4. Installa le regole udev in `/usr/lib/udev/rules.d/70-gear-manager.rules`.
5. Installa l'icona e il file `.desktop` nel launcher di sistema.

### Metodo 2: Esecuzione Diretta da Sorgente (Sviluppo)

1. Installa le dipendenze richieste:
   ```bash
   sudo pacman -S python python-pyqt6
   # Opzionali per funzionalità mouse avanzate:
   sudo pacman -S openrazer-daemon python-openrazer
   ```
2. Installa le regole udev:
   ```bash
   ./install-udev.sh
   ```
3. Avvia l'interfaccia grafica:
   ```bash
   python3 -m gear_manager.gui
   ```
   Oppure usa la CLI:
   ```bash
   python3 -m gear_manager.cli status
   ```

---

## 🔒 Regole udev (Accesso Senza Sudo)

Per consentire al proprio utente di accedere ai nodi USB/HID (`/dev/hidraw*`) di tastiera, mouse e cuffie senza privilegi di root, Gear Manager include la regola `70-gear-manager.rules`.

Per installarla:
```bash
gear-ctl permissions --install
```
oppure esegui lo script:
```bash
./install-udev.sh
```

---

## 💻 Utilizzo da Riga di Comando (`gear-ctl`)

### 1. Stato Completo del Setup
```bash
gear-ctl status
```
Mostra un report dettagliato per ciascuna periferica (tipo, stato di connessione, percentuale di batteria, DPI, polling rate, volume audio).

### 2. Monitoraggio Batteria Rapido
```bash
gear-ctl battery
```
Output sintetico:
```text
⌨️ G515 TKL Lightspeed: 15% (In uso) | 🖱️ DeathAdder V3 HyperSpeed: 88% (In uso) | 🎧 BlackShark V2 HyperSpeed: 100% (In uso)
```

### 3. Output JSON per Waybar / Polybar
```bash
gear-ctl battery --json
```
Esempio di configurazione modulo Waybar (`~/.config/waybar/config`):
```json
"custom/gear_battery": {
    "exec": "gear-ctl battery --json",
    "return-type": "json",
    "format": "{}",
    "format-text": "{tray_text}",
    "tooltip-format": "{tooltip}",
    "interval": 30
}
```

### 4. Selezione Periferiche Gestite
```bash
# Elenca periferiche e stato di gestione
gear-ctl list

# Disabilita il monitoraggio di una periferica
gear-ctl manage razer_blackshark off

# Riabilita il monitoraggio
gear-ctl manage razer_blackshark on
```

### 5. Controlli Tastiera Logitech G515
```bash
# Imposta colore statico cyan Logitech
gear-ctl keyboard color "#00B8FC"

# Imposta colore rosso al 70% di luminosità
gear-ctl keyboard color red -b 70

# Effetto respiro a velocità 8
gear-ctl keyboard effect breathe -c "#FF0055" -s 8

# Effetto onda da sinistra a destra
gear-ctl keyboard effect wave --direction left-to-right

# Spegni i LED della tastiera
gear-ctl keyboard off
```

### 6. Controlli Mouse Razer DeathAdder V3
```bash
# Imposta risoluzione DPI a 1600
gear-ctl mouse --dpi 1600

# Imposta polling rate a 1000 Hz
gear-ctl mouse --poll 1000
```

---

## 🔄 Retrocompatibilità

Tutti i comandi legacy di `g515-ctl` e `g515-gui` continuano a funzionare normalmente tramite alias automatici per garantire la continuità d'uso:
```bash
g515-ctl status
g515-ctl color "#00B8FC"
g515-gui
```

---

## 📁 File di Configurazione

I profili e le preferenze delle periferiche sono salvati in formato JSON:
- Percorso: `~/.config/gear-manager/config.json`
- Le configurazioni precedenti in `~/.config/g515-manager/config.json` vengono migrate automaticamente al primo avvio.

---

## 📄 Licenza

Distribuito sotto licenza **MIT**. Consulta il file `LICENSE` per maggiori dettagli.
