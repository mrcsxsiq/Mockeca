import ServiceManagement

/// The choices of the Settings window, over the engine.
extension Capture {
    var settingsActions: SettingsActions {
        SettingsActions(
            move: { await self.move(to: $0) },
            http2: { self.engine?.setHttp2(on: $0) },
            liveMessages: { self.live.enabled = $0 },
            company: { self.goThrough(company: $0) },
            keep: { self.keep($0) },
            openAtLogin: { open in
                do {
                    if open {
                        try SMAppService.mainApp.register()
                    } else {
                        try SMAppService.mainApp.unregister()
                    }
                    return nil
                } catch {
                    return error.localizedDescription
                }
            },
            opensAtLogin: { SMAppService.mainApp.status == .enabled }
        )
    }

    var hostActions: HostActions {
        HostActions(
            list: { self.engine?.listedHosts() ?? [] },
            set: { self.engine?.setUserHosts(chosen: $0, without: $1) },
            setInProject: { pattern, choice in
                do {
                    try self.engine?.setProjectHost(pattern: pattern, choice: choice)
                    self.projectWasWritten()
                    return nil
                } catch {
                    return self.message(of: error)
                }
            }
        )
    }

    /// Puts what was chosen in Settings in force, once the proxy runs.
    func applySettings() async {
        guard let engine else { return }
        engine.setHttp2(on: settings.http2)
        hosts.actions = hostActions
        hosts.apply()
        security.actions = securityActions
        security.apply()
        live.enabled = settings.liveMessages
        keep(settings.kept)
        // Before the proxy of macOS, which it may then replace.
        if let reason = goThrough(company: settings.company) {
            problem = reason
        }
        if !settings.startsCapturing {
            setPaused(true)
        }
        if settings.turnsOnMacProxy {
            await useMacProxy()
        }
    }

    private func goThrough(company: String) -> String? {
        do {
            try engine?.setCompanyProxy(address: company)
            return nil
        } catch {
            return message(of: error)
        }
    }

    private func keep(_ count: Int) {
        engine?.setKept(count: UInt32(count))
        traffic.limit = count
    }

    /// The reason when the port could not be opened.
    private func move(to port: UInt16) async -> String? {
        guard let engine else { return nil }
        // It did not start on the port chosen before.
        guard let old = listeningPort else {
            return await listen(on: port)
        }
        // What is connected points at the old port.
        if !devices.isEmpty {
            await disconnectDevices()
        }
        do {
            let moved = try await Task.detached { try engine.setPort(port: port) }.value
            traffic.forgetName(port: old)
            listening(at: moved)
            return nil
        } catch {
            return message(of: error)
        }
    }
}
