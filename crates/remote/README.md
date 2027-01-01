# hearth-sync-remote: Hearth's sync API over HTTP

Every request of the sync API, sent once; what to do about a lost answer is
the engine's decision. An answer is checked before it is passed on, and one
that did not come from Hearth (a proxy's page, a Wi-Fi sign-in page) counts as
no answer. It also holds the sign-in of a device, in the browser or by a typed
code, the device's token and its renewal, and the bandwidth limits.
