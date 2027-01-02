# Mockeca guide

Mockeca sits between an app and its servers. It shows the traffic, answers in place of the server when you say so, and stops a request at a breakpoint. To install it, see [Install](../README.md#install).

## First run

Mockeca asks three permissions, once: to have its certificate trusted on this Mac (macOS asks for your password), to be reached by devices of the local network, and to send notifications. Each can be left for later; **Mockeca > Set Up This Mac…** opens the screen again.

Mockeca makes a certificate of its own on each Mac. Its private key stays in your Keychain.

## Hosts

Mockeca decrypts only the hosts you choose. The others pass through untouched.

- A host shows in the list as **Not read**, with a **Read** button. Requests are listed from its next connection on.
- A project reads its own hosts.
- **Settings > Hosts** lists every host and what to do with it: read, pass through or block. Apple and Google services pass through.

## Connect a device

Choose **Capture > Connect Device…**. The sheet has a tab for each kind of device, with the address of this Mac and a QR code.

### iPhone

1. Join the same Wi-Fi as the Mac.
2. On the iPhone: Settings > Wi-Fi > (i) next to the network > Configure Proxy > Manual. Enter the server and port shown in the sheet.
3. Allow the iPhone in Mockeca when it asks.
4. Point the camera at the QR code, download the profile, then install it in Settings.
5. Turn on the Mockeca certificate in Settings > General > About > Certificate Trust Settings.

When you are done, set Configure Proxy back to Off, or the iPhone loses its internet when Mockeca closes.

### Android phone

1. Join the same Wi-Fi as the Mac.
2. Edit the Wi-Fi network and choose a manual proxy, with the host and port shown in the sheet.
3. Allow the phone in Mockeca when it asks.
4. Scan the QR code to download the certificate, search the settings for "CA certificate" and install it.
5. Let your debug build accept it, as in [Android apps](#android-apps).

When you are done, set the proxy of the network back to None.

### iOS Simulator

Open the simulator, then press **Prepare simulator**. Mockeca installs the certificate in the booted simulators and turns on the macOS proxy, which simulators use.

**Disconnect All**, or quitting Mockeca, puts the proxy of the Mac back.

### Android Emulator

1. Open the emulator, then press **Prepare emulator**. Mockeca finds it through `adb`, points it at the proxy and leaves the certificate in its Downloads folder.
2. In the emulator, search the settings for "CA certificate" and install it.
3. Let your debug build accept it, as in [Android apps](#android-apps).

### Android apps

Browsers accept a certificate you install; apps do not, unless their debug build says so. Add `res/xml/network_security_config.xml` and name it in the manifest with `android:networkSecurityConfig="@xml/network_security_config"`:

```xml
<?xml version="1.0" encoding="utf-8"?>
<network-security-config>
    <debug-overrides>
        <trust-anchors>
            <certificates src="user" />
            <certificates src="system" />
        </trust-anchors>
    </debug-overrides>
</network-security-config>
```

The Connect device sheet has a button that copies it. It changes debug builds only.

### Apps of the Mac

Turn on **Settings > Proxy > Turn on the macOS proxy** to have Mockeca do it each time it opens. Mockeca puts the proxy back when it quits, and also after a crash.

## Work with the traffic

Right-click a request to:

- mock its response, or save it in a project and edit it;
- stop the next one at the request or at the response, to change it before it goes on;
- create a rule from it, repeat it or copy it as cURL.

**File > All Projects…** lists and creates projects. A project is a folder you can keep in Git: see [the file format](PROJECT-FORMAT.md). **File > Import…** reads HAR, Postman, OpenAPI and cURL; **File > Export…** writes the project. Rules, Scenarios and Devices are in the sidebar.

Values that are secret, such as tokens and cookies, are hidden before anything is written to a file. **Settings > Security** lists the names.

## Without the window

**Settings > Command line** installs the `mockeca` command and builds the line for your tests. See [Command line](../README.md#command-line).

## When something does not work

| What you see | What to do |
|---|---|
| Nothing arrives from a phone | Check that it is on the same Wi-Fi as the Mac, with no VPN, and that you allowed it. Guest networks often keep devices from reaching each other. |
| The device is connected but an app sends nothing | Some apps ignore the proxy of the system, such as Flutter with the default HTTP client of Dart. Configure the proxy in the app's debug build. |
| A host shows as **Refused** | The app does not accept the certificate. On Android, see [Android apps](#android-apps). An app that pins the certificate of its server cannot be read: pass that host through. |
| The port is taken | Choose another in **Settings > Proxy**. |
| The Mac needs a proxy to reach the servers | Enter it in **Settings > Proxy > Company proxy**. |
| The Mac lost its internet | Open Mockeca and quit it. If that does not help, turn off the proxies in System Settings > Network > your network > Details > Proxies. |

## Remove the certificate

Do this on a device you no longer use with Mockeca.

- **iPhone:** Settings > General > VPN & Device Management > the Mockeca profile > Remove Profile.
- **Android:** search the settings for "user credentials" and remove the Mockeca one.
- **iOS Simulator:** Device > Erase All Content and Settings.
- **Mac:** in Keychain Access, delete the certificate whose name starts with "Mockeca CA".

## Report a problem

**Help > Report a Problem…** opens a new issue on GitHub. The issue is public: do not paste captured traffic, tokens or certificates. For a security problem, see [SECURITY.md](../SECURITY.md).
