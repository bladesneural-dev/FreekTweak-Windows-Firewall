package com.freektweak.mobile;

import android.content.Context;
import android.content.pm.PackageManager;
import android.net.ConnectivityManager;
import android.os.Process;
import android.util.Log;

import java.io.EOFException;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.DatagramPacket;
import java.net.DatagramSocket;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.security.MessageDigest;
import java.security.SecureRandom;
import java.util.HashMap;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

public final class SocksRelayServer {
    private static final String TAG = "SocksRelay";

    public interface Protector {
        boolean protect(Socket s) throws Exception;
        boolean protect(DatagramSocket s) throws Exception;
    }

    public interface NetworkState {
        boolean wifi();
        boolean mobile();
    }

    private final Context context;
    private final ConnectivityManager cm;
    private final RulesStore rules;
    private final DomainBlocklist blocklist;
    private final Protector protector;
    private final NetworkState networkState;
    private final ExecutorService pool = Executors.newCachedThreadPool();
    private final SecureRandom random = new SecureRandom();
    private ServerSocket server;
    private Thread acceptThread;
    private volatile boolean running;
    private String token = "";

    public SocksRelayServer(Context context, Protector protector, NetworkState networkState) {
        this.context = context.getApplicationContext();
        this.cm = (ConnectivityManager) context.getSystemService(Context.CONNECTIVITY_SERVICE);
        this.rules = new RulesStore(context);
        this.blocklist = DomainBlocklist.get(context);
        this.protector = protector;
        this.networkState = networkState;
    }

    public synchronized int start() throws IOException {
        if (running) return server.getLocalPort();
        byte[] bytes = new byte[24];
        random.nextBytes(bytes);
        StringBuilder sb = new StringBuilder();
        for (byte x : bytes) sb.append(String.format("%02x", x));
        token = sb.toString();

        server = new ServerSocket(0, 128, InetAddress.getByName("127.0.0.1"));
        running = true;
        acceptThread = new Thread(this::acceptLoop, "wg-socks-accept");
        acceptThread.start();
        return server.getLocalPort();
    }

    public synchronized void stop() {
        running = false;
        try {
            if (server != null) server.close();
        } catch (IOException ignored) {
        }
        pool.shutdownNow();
    }

    public String user() {
        return token;
    }

    public String password() {
        return token;
    }

    private void acceptLoop() {
        while (running) {
            try {
                Socket socket = server.accept();
                socket.setTcpNoDelay(true);
                pool.execute(() -> handle(socket));
            } catch (IOException e) {
                if (running) Log.w(TAG, "accept", e);
            }
        }
    }

    private void handle(Socket client) {
        String targetText = "?";
        String app = "?";
        String proto = "TCP";
        boolean opened = false;
        try {
            InputStream in = client.getInputStream();
            OutputStream out = client.getOutputStream();
            if (!auth(in, out)) return;

            byte[] head = readN(in, 3);
            int cmd = head[1] & 0xff;
            Endpoint source = readAddress(in);
            Endpoint originalDest = readAddress(in);
            Endpoint target = readAddress(in);
            targetText = target.toString();
            proto = cmd == 5 ? "UDP" : "TCP";

            int uid = resolveUid(cmd == 5 ? 17 : 6, source, originalDest);
            app = appName(uid);

            if (!allowed(uid, target)) {
                writeResponse(out, 1);
                TrafficLog.get().log(app, proto, targetText, "БЛОК", blockReason(uid, target));
                return;
            }

            if (cmd == 1) {
                TrafficLog.get().connectionOpen();
                opened = true;
                relayTcp(client, in, out, target, app, targetText, useXray(uid));
            } else if (cmd == 5) {
                TrafficLog.get().connectionOpen();
                opened = true;
                relayUdp(client, in, out, app, useXray(uid));
            } else {
                writeResponse(out, 7);
            }
        } catch (EOFException ignored) {
        } catch (Exception e) {
            Log.d(TAG, "session ended: " + e.getMessage());
        } finally {
            if (opened) TrafficLog.get().connectionClose();
            try {
                client.close();
            } catch (IOException ignored) {
            }
        }
    }

    private boolean auth(InputStream in, OutputStream out) throws IOException {
        byte[] greeting = readN(in, 2);
        int methodsCount = greeting[1] & 0xff;
        byte[] methods = readN(in, methodsCount);
        boolean userpass = false;
        for (byte method : methods) {
            if ((method & 0xff) == 2) userpass = true;
        }
        if ((greeting[0] & 0xff) != 5 || !userpass) {
            out.write(new byte[]{5, (byte) 255});
            out.flush();
            return false;
        }
        out.write(new byte[]{5, 2});
        out.flush();

        int version = in.read();
        int userLength = in.read();
        if (version != 1 || userLength <= 0) return false;
        byte[] user = readN(in, userLength);
        int passLength = in.read();
        if (passLength <= 0) return false;
        byte[] pass = readN(in, passLength);
        boolean ok = MessageDigest.isEqual(user, token.getBytes("UTF-8"))
                && MessageDigest.isEqual(pass, token.getBytes("UTF-8"));
        out.write(new byte[]{1, (byte) (ok ? 0 : 1)});
        out.flush();
        return ok;
    }

    private int resolveUid(int protocol, Endpoint source, Endpoint dest) {
        try {
            InetSocketAddress local = source.socketAddress();
            InetSocketAddress remote = dest.socketAddress();
            return cm.getConnectionOwnerUid(protocol, local, remote);
        } catch (Exception e) {
            return Process.INVALID_UID;
        }
    }

    private String appName(int uid) {
        if (uid == Process.INVALID_UID) return "неизвестно";
        try {
            String name = context.getPackageManager().getNameForUid(uid);
            if (name == null) return "uid " + uid;
            int colon = name.indexOf(':');
            if (colon > 0) name = name.substring(0, colon);
            try {
                return context.getPackageManager()
                        .getApplicationLabel(context.getPackageManager().getApplicationInfo(name, 0))
                        .toString();
            } catch (PackageManager.NameNotFoundException ignored) {
                return name;
            }
        } catch (Exception e) {
            return "uid " + uid;
        }
    }

    /** Per-app route: direct, xray (fail-closed if Xray is down) or auto (global Xray switch). */
    private boolean useXray(int uid) throws IOException {
        String route = rules.routeForUid(uid);
        boolean active = XrayManager.get(context).active();
        if (RulesStore.ROUTE_DIRECT.equals(route)) return false;
        if (RulesStore.ROUTE_XRAY.equals(route) && !active) throw new IOException("Xray не активен для приложения");
        return active;
    }

    private boolean allowed(int uid, Endpoint target) {
        if (uid == Process.INVALID_UID && rules.blockUnknownUid()) return false;
        if (rules.isBlocked(uid, networkState.wifi(), networkState.mobile())) return false;
        return blocklist.blockedCategory(target.host, rules) == null;
    }

    private String blockReason(int uid, Endpoint target) {
        if (uid == Process.INVALID_UID) return "UID не определён";
        if (rules.isBlocked(uid, networkState.wifi(), networkState.mobile())) return "правило приложения";
        String category = blocklist.blockedCategory(target.host, rules);
        return category == null ? "" : category;
    }

    private void relayTcp(Socket client, InputStream clientIn, OutputStream clientOut,
                          Endpoint target, String app, String targetText, boolean xray) throws Exception {
        Socket upstream = xray ? connectXrayTcp(target) : connectDirectTcp(target);
        writeResponse(clientOut, 0);
        TrafficLog.get().log(app, "TCP", targetText, xray ? "XRAY" : "OK", xray ? "через Xray" : "");

        InputStream upstreamIn = upstream.getInputStream();
        OutputStream upstreamOut = upstream.getOutputStream();
        Thread downloadThread = new Thread(
                () -> pipe(upstreamIn, clientOut, true, upstream, client), "wg-upstream");
        downloadThread.start();
        pipe(clientIn, upstreamOut, false, upstream, client);
        try {
            downloadThread.join(1500);
        } catch (InterruptedException ignored) {
        }
    }

    private Socket connectDirectTcp(Endpoint target) throws Exception {
        Socket upstream = new Socket();
        protector.protect(upstream);
        upstream.setTcpNoDelay(true);
        upstream.connect(target.socketAddress(), 10000);
        return upstream;
    }

    /** Connects to the Xray loopback SOCKS inbound and asks it for the original target. */
    private Socket connectXrayTcp(Endpoint target) throws Exception {
        int port = XrayManager.get(context).socksPort();
        if (port <= 0) throw new IOException("Xray SOCKS port unavailable");
        Socket upstream = new Socket();
        protector.protect(upstream);
        upstream.setTcpNoDelay(true);
        upstream.connect(new InetSocketAddress("127.0.0.1", port), 5000);

        InputStream in = upstream.getInputStream();
        OutputStream out = upstream.getOutputStream();
        out.write(new byte[]{5, 1, 0});
        out.flush();
        byte[] method = readN(in, 2);
        if (method[0] != 5 || method[1] != 0) throw new IOException("Xray SOCKS auth failed");

        out.write(new byte[]{5, 1, 0});
        out.write(target.encoded);
        out.flush();
        byte[] head = readN(in, 4);
        if (head[0] != 5 || (head[1] & 0xff) != 0) {
            throw new IOException("Xray connect failed, rep=" + (head[1] & 0xff));
        }
        consumeSocksBindAddress(in, head[3] & 0xff);
        return upstream;
    }

    private static void consumeSocksBindAddress(InputStream in, int atype) throws IOException {
        if (atype == 1) readN(in, 4);
        else if (atype == 4) readN(in, 16);
        else if (atype == 3) {
            int length = in.read();
            if (length <= 0) throw new IOException("bad Xray bind address");
            readN(in, length);
        } else throw new IOException("bad Xray bind type " + atype);
        readN(in, 2);
    }

    private void pipe(InputStream in, OutputStream out, boolean download, Socket a, Socket b) {
        byte[] buffer = new byte[32768];
        try {
            int n;
            while ((n = in.read(buffer)) >= 0) {
                out.write(buffer, 0, n);
                out.flush();
                if (download) TrafficLog.get().addDown(n);
                else TrafficLog.get().addUp(n);
            }
        } catch (IOException ignored) {
        } finally {
            try {
                a.close();
            } catch (IOException ignored) {
            }
            try {
                b.close();
            } catch (IOException ignored) {
            }
        }
    }

    /** Standard SOCKS5 UDP association backed by the Xray loopback inbound. */
    private final class XrayUdpAssociation {
        final Socket control;
        final DatagramSocket udp;
        final InetSocketAddress bind;
        final Thread reader;
        volatile boolean closed;

        XrayUdpAssociation(OutputStream controlOut) throws Exception {
            int port = XrayManager.get(context).socksPort();
            if (port <= 0) throw new IOException("Xray SOCKS port unavailable");
            control = new Socket();
            protector.protect(control);
            control.setTcpNoDelay(true);
            control.connect(new InetSocketAddress("127.0.0.1", port), 5000);

            InputStream in = control.getInputStream();
            OutputStream out = control.getOutputStream();
            out.write(new byte[]{5, 1, 0});
            out.flush();
            byte[] method = readN(in, 2);
            if (method[0] != 5 || method[1] != 0) throw new IOException("Xray SOCKS auth failed");

            out.write(new byte[]{5, 3, 0, 1, 0, 0, 0, 0, 0, 0});
            out.flush();
            byte[] head = readN(in, 4);
            if (head[0] != 5 || (head[1] & 0xff) != 0) {
                throw new IOException("Xray UDP associate failed, rep=" + (head[1] & 0xff));
            }
            bind = readSocksBindAddress(in, head[3] & 0xff);

            udp = new DatagramSocket();
            protector.protect(udp);
            udp.connect(bind);
            reader = new Thread(() -> udpReader(controlOut), "xray-udp-rx");
            reader.start();
        }

        void send(Endpoint endpoint, byte[] payload) throws IOException {
            byte[] packet = new byte[3 + endpoint.encoded.length + payload.length];
            packet[2] = 0; // FRAG must be zero; no fragmentation support
            System.arraycopy(endpoint.encoded, 0, packet, 3, endpoint.encoded.length);
            System.arraycopy(payload, 0, packet, 3 + endpoint.encoded.length, payload.length);
            udp.send(new DatagramPacket(packet, packet.length, bind));
        }

        private void udpReader(OutputStream controlOut) {
            byte[] buffer = new byte[65535];
            while (!closed) {
                try {
                    DatagramPacket packet = new DatagramPacket(buffer, buffer.length);
                    udp.receive(packet);
                    int length = packet.getLength();
                    if (length < 8 || buffer[0] != 0 || buffer[1] != 0 || buffer[2] != 0) continue;
                    int encodedLength = socksEncodedLength(buffer, 3, length);
                    byte[] encoded = new byte[encodedLength];
                    System.arraycopy(buffer, 3, encoded, 0, encodedLength);
                    Endpoint endpoint = parseAddress(encoded);
                    int payloadLength = length - 3 - encodedLength;
                    byte[] payload = new byte[payloadLength];
                    System.arraycopy(buffer, 3 + encodedLength, payload, 0, payloadLength);
                    writeUdpFrame(controlOut, endpoint, payload);
                    TrafficLog.get().addDown(payload.length);
                } catch (IOException e) {
                    close();
                }
            }
        }

        void close() {
            closed = true;
            try { udp.close(); } catch (Exception ignored) {}
            try { control.close(); } catch (Exception ignored) {}
        }
    }

    private static InetSocketAddress readSocksBindAddress(InputStream in, int atype) throws IOException {
        InetAddress address;
        if (atype == 1) address = InetAddress.getByAddress(readN(in, 4));
        else if (atype == 4) address = InetAddress.getByAddress(readN(in, 16));
        else if (atype == 3) {
            int length = in.read();
            if (length <= 0) throw new IOException("bad Xray bind address");
            address = InetAddress.getByName(new String(readN(in, length), "UTF-8"));
        } else throw new IOException("bad Xray bind type " + atype);
        int port = ((in.read() & 0xff) << 8) | (in.read() & 0xff);
        if (address.isAnyLocalAddress()) address = InetAddress.getByName("127.0.0.1");
        return new InetSocketAddress(address, port);
    }

    private static int socksEncodedLength(byte[] data, int offset, int available) throws IOException {
        if (available <= offset) throw new IOException("short socks udp packet");
        int atype = data[offset] & 0xff;
        int length;
        if (atype == 1) length = 7;
        else if (atype == 4) length = 19;
        else if (atype == 3) {
            if (available <= offset + 1) throw new IOException("short socks domain");
            length = 4 + (data[offset + 1] & 0xff);
        } else throw new IOException("bad socks udp atype " + atype);
        if (available < offset + length) throw new IOException("truncated socks udp address");
        return length;
    }

    private final class UdpEnd {
        final Endpoint target;
        final DatagramSocket socket;
        final Thread reader;
        volatile boolean closed;

        UdpEnd(Endpoint target, OutputStream controlOut) throws Exception {
            this.target = target;
            socket = new DatagramSocket();
            protector.protect(socket);
            socket.connect(target.socketAddress());
            reader = new Thread(() -> udpReader(controlOut), "wg-udp-rx");
            reader.start();
        }

        void send(byte[] data) throws IOException {
            socket.send(new DatagramPacket(data, data.length, target.inetAddress(), target.port));
        }

        private void udpReader(OutputStream controlOut) {
            byte[] buffer = new byte[65535];
            while (!closed) {
                try {
                    DatagramPacket packet = new DatagramPacket(buffer, buffer.length);
                    socket.receive(packet);
                    byte[] payload = new byte[packet.getLength()];
                    System.arraycopy(buffer, 0, payload, 0, payload.length);
                    writeUdpFrame(controlOut, target, payload);
                    TrafficLog.get().addDown(payload.length);
                } catch (IOException e) {
                    close();
                }
            }
        }

        void close() {
            closed = true;
            try {
                socket.close();
            } catch (Exception ignored) {
            }
        }
    }

    private void relayUdp(Socket client, InputStream in, OutputStream out,
                          String app, boolean useXray) throws Exception {
        writeResponse(out, 0);
        HashMap<String, UdpEnd> endpoints = new HashMap<>();
        XrayUdpAssociation xrayUdp = null;
        boolean logged = false;
        try {
            if (useXray) xrayUdp = new XrayUdpAssociation(out);
            while (true) {
                byte[] header = readN(in, 3);
                int dataLength = ((header[0] & 0xff) << 8) | (header[1] & 0xff);
                int headerLength = header[2] & 0xff;
                int addressLength = headerLength - 3;
                if (addressLength < 3) throw new IOException("bad udp frame");
                byte[] encoded = readN(in, addressLength);
                Endpoint endpoint = parseAddress(encoded);
                byte[] payload = readN(in, dataLength);
                if (!logged) {
                    TrafficLog.get().log(app, "UDP", endpoint.toString(), useXray ? "XRAY" : "OK", useXray ? "через Xray" : "");
                    logged = true;
                }

                String blocked = blocklist.blockedCategory(endpoint.host, rules);
                if (blocked != null) {
                    TrafficLog.get().log(app, "UDP", endpoint.toString(), "БЛОК", blocked);
                    continue;
                }

                if (useXray) {
                    xrayUdp.send(endpoint, payload);
                } else {
                    String key = endpoint.atype + ":" + endpoint.host + ":" + endpoint.port;
                    UdpEnd udpEnd = endpoints.get(key);
                    if (udpEnd == null || udpEnd.closed) {
                        udpEnd = new UdpEnd(endpoint, out);
                        endpoints.put(key, udpEnd);
                    }
                    udpEnd.send(payload);
                }
                TrafficLog.get().addUp(payload.length);
            }
        } finally {
            if (xrayUdp != null) xrayUdp.close();
            for (Map.Entry<String, UdpEnd> entry : endpoints.entrySet()) entry.getValue().close();
        }
    }

    private synchronized void writeUdpFrame(OutputStream out, Endpoint endpoint, byte[] payload) {
        try {
            int headerLength = 3 + endpoint.encoded.length;
            out.write((payload.length >>> 8) & 0xff);
            out.write(payload.length & 0xff);
            out.write(headerLength & 0xff);
            out.write(endpoint.encoded);
            out.write(payload);
            out.flush();
        } catch (IOException ignored) {
        }
    }

    private Endpoint readAddress(InputStream in) throws IOException {
        int atype = in.read();
        if (atype < 0) throw new EOFException();

        if (atype == 1) {
            byte[] address = readN(in, 4);
            int port = ((in.read() & 0xff) << 8) | (in.read() & 0xff);
            byte[] encoded = new byte[7];
            encoded[0] = 1;
            System.arraycopy(address, 0, encoded, 1, 4);
            encoded[5] = (byte) (port >>> 8);
            encoded[6] = (byte) port;
            return new Endpoint(1, address, InetAddress.getByAddress(address).getHostAddress(), port, encoded);
        }

        if (atype == 4) {
            byte[] address = readN(in, 16);
            int port = ((in.read() & 0xff) << 8) | (in.read() & 0xff);
            byte[] encoded = new byte[19];
            encoded[0] = 4;
            System.arraycopy(address, 0, encoded, 1, 16);
            encoded[17] = (byte) (port >>> 8);
            encoded[18] = (byte) port;
            return new Endpoint(4, address, InetAddress.getByAddress(address).getHostAddress(), port, encoded);
        }

        if (atype == 3) {
            int length = in.read();
            if (length <= 0) throw new IOException("bad domain");
            byte[] address = readN(in, length);
            int port = ((in.read() & 0xff) << 8) | (in.read() & 0xff);
            byte[] encoded = new byte[4 + length];
            encoded[0] = 3;
            encoded[1] = (byte) length;
            System.arraycopy(address, 0, encoded, 2, length);
            encoded[2 + length] = (byte) (port >>> 8);
            encoded[3 + length] = (byte) port;
            return new Endpoint(3, address, new String(address, "UTF-8"), port, encoded);
        }

        throw new IOException("bad address type " + atype);
    }

    private Endpoint parseAddress(byte[] encoded) throws IOException {
        int atype = encoded[0] & 0xff;
        if (atype == 1 && encoded.length >= 7) {
            byte[] address = new byte[4];
            System.arraycopy(encoded, 1, address, 0, 4);
            int port = ((encoded[5] & 0xff) << 8) | (encoded[6] & 0xff);
            return new Endpoint(1, address, InetAddress.getByAddress(address).getHostAddress(), port, encoded);
        }
        if (atype == 4 && encoded.length >= 19) {
            byte[] address = new byte[16];
            System.arraycopy(encoded, 1, address, 0, 16);
            int port = ((encoded[17] & 0xff) << 8) | (encoded[18] & 0xff);
            return new Endpoint(4, address, InetAddress.getByAddress(address).getHostAddress(), port, encoded);
        }
        if (atype == 3 && encoded.length >= 4) {
            int length = encoded[1] & 0xff;
            byte[] address = new byte[length];
            System.arraycopy(encoded, 2, address, 0, length);
            int port = ((encoded[2 + length] & 0xff) << 8) | (encoded[3 + length] & 0xff);
            return new Endpoint(3, address, new String(address, "UTF-8"), port, encoded);
        }
        throw new IOException("bad encoded address");
    }

    private void writeResponse(OutputStream out, int rep) throws IOException {
        out.write(new byte[]{5, (byte) rep, 0, 1, 0, 0, 0, 0, 0, 0});
        out.flush();
    }

    private static byte[] readN(InputStream in, int length) throws IOException {
        byte[] result = new byte[length];
        int offset = 0;
        while (offset < length) {
            int read = in.read(result, offset, length - offset);
            if (read < 0) throw new EOFException();
            offset += read;
        }
        return result;
    }
}
