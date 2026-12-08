# FreekTweak local SOCKS5 attribution extension

`freektweak-android` uses a vendored, MIT-licensed copy of `hev-socks5-tunnel` 2.20.0
with a local wire-protocol extension. The tunnel remains inside the app process and
connects only to a random localhost port protected by a random per-session
username/password.

After normal SOCKS5 authentication, the client sends:

```text
VER CMD RSV SRC.ATYP SRC.ADDR SRC.PORT ORIG.ATYP ORIG.ADDR ORIG.PORT DST.ATYP DST.ADDR DST.PORT
```

- `SRC` is the numeric TUN-side source endpoint of the original application socket.
- `ORIG` is the original packet destination before DNS mapping/forwarding.
- `DST` is the normal hev destination after mapped-DNS resolution (domain name when available).

The app relay uses `ConnectivityManager.getConnectionOwnerUid(protocol, SRC, ORIG)` on
Android 10+ to attribute traffic to the originating UID. `SRC` is therefore always kept
numeric; it must not be converted into a mapped-DNS hostname.

UDP is carried in hev `udp: tcp` mode. Each UDP datagram uses hev's UDP-in-TCP frame:

```text
DATLEN(2) HDRLEN(1) ATYP ADDR PORT PAYLOAD
```

The extended SOCKS5 request format is private to this app and is not compatible with a
generic upstream SOCKS5 proxy. Do not remove the localhost credential check: without it,
other local apps could use the relay as an open proxy.
