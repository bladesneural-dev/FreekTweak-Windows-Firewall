package com.freektweak.winguard;

import java.net.InetAddress;
import java.net.InetSocketAddress;

final class Endpoint {
    final int atype;
    final byte[] addressBytes;
    final String host;
    final int port;
    final byte[] encoded;

    Endpoint(int atype, byte[] addressBytes, String host, int port, byte[] encoded) {
        this.atype = atype;
        this.addressBytes = addressBytes;
        this.host = host;
        this.port = port;
        this.encoded = encoded;
    }

    boolean isIp() { return atype == 1 || atype == 4; }

    InetAddress inetAddress() throws java.net.UnknownHostException {
        if (isIp()) return InetAddress.getByAddress(addressBytes);
        return InetAddress.getByName(host);
    }

    InetSocketAddress socketAddress() throws java.net.UnknownHostException {
        return new InetSocketAddress(inetAddress(), port);
    }

    public String toString() { return host + ":" + port; }
}
