# Xray/libXray third-party notices

FreekTweak Android can optionally use the official, unmodified Android build of
[XTLS/libXray](https://github.com/XTLS/libXray), currently release `v26.11.9`.

- libXray license: MIT — <https://github.com/XTLS/libXray/blob/main/LICENSE>
- Xray-core license: MPL-2.0 / applicable bundled licenses — <https://github.com/XTLS/Xray-core>
- official artifact: `libxray-android.zip` from the XTLS/libXray GitHub release

The artifact is downloaded by `tools/build-android.ps1` and verified against a pinned
SHA256 hash. It is intentionally not committed to this repository. Xray-core is used as
a separate upstream networking engine; FreekTweak policy enforcement, UID attribution,
and firewall decisions remain in the FreekTweak code.
