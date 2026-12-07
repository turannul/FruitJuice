## FruitJuice

- **Driver** (`fruitjuice-dkms`): creates a dummy device in `/sys/class/power_supply` so UPower can track it.
- **Daemon** (`fruitjuiced`): fills the information in over Wi-Fi using `netmuxd`.

The driver exposes a single control device at `/dev/fruitjuice`. The daemon package
ships a udev rule that grants the active local user access to it, so the daemon can
keep running as a user service.

## Requirements

- DKMS and the headers for your running kernel
- `netmuxd` (system daemon), for the Wi-Fi transport
- iOS device paired and trusted with this machine

## Pairing / trust

The daemon talks to iOS devices through the Apple usbmuxd/companion stack, so the
device has to be paired and trusted first. If you have `idevicepair` from the
`libimobiledevice` tools installed, pair and trust the device with it:

```
idevicepair pair
idevicepair validate
```

If you use a different `idevice`/`libimobiledevice` based tool, use its equivalent pairing/trust action there.
The daemon will not talk to an untrusted device.
