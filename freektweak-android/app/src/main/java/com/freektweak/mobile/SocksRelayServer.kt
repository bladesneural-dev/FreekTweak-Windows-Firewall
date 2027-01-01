package com.freektweak.mobile

import android.content.Context
import android.content.pm.PackageManager
import android.net.ConnectivityManager
import android.os.Process
import android.util.Log
import java.io.EOFException
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.Socket
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.concurrent.Executors

class SocksRelayServer(context: Context, private val protector: Protector, private val networkState: NetworkState) {
    interface Protector {
        @Throws(Exception::class)
        fun protect(s: Socket): Boolean

        @Throws(Exception::class)
        fun protect(s: DatagramSocket): Boolean
    }

    interface NetworkState {
        fun wifi(): Boolean
        fun mobile(): Boolean
    }

    private val context: Context = context.applicationContext
    private val cm: ConnectivityManager? =
        context.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
    private val rules = RulesStore(context)
    private val pool = Executors.newCachedThreadPool()
    private val random = SecureRandom()
    private var server: ServerSocket? = null
    private var acceptThread: Thread? = null

    @Volatile
    private var running = false
    private var token = ""

    init {
        DomainBlocklist.init(context)
    }

    @Synchronized
    @Throws(IOException::class)
    fun start(): Int {
        server?.let {
            if (running) return it.localPort
        }
        val bytes = ByteArray(24)
        random.nextBytes(bytes)
        val sb = StringBuilder()
        for (x in bytes) sb.append(String.format("%02x", x))
        token = sb.toString()

        val srv = ServerSocket(0, 128, InetAddress.getByName("127.0.0.1"))
        server = srv
        running = true
        acceptThread = Thread({ acceptLoop() }, "wg-socks-accept").also { it.start() }
        return srv.localPort
    }

    @Synchronized
    fun stop() {
        running = false
        try {
            server?.close()
        } catch (_: IOException) {
        }
        pool.shutdownNow()
    }

    fun user() = token
    fun password() = token

    private fun acceptLoop() {
        while (running) {
            try {
                val socket = server?.accept() ?: break
                socket.tcpNoDelay = true
                pool.execute { handle(socket) }
            } catch (e: IOException) {
                if (running) Log.w(TAG, "accept", e)
            }
        }
    }

    private fun handle(client: Socket) {
        var targetText = "?"
        var app = "?"
        var proto = "TCP"
        var opened = false
        try {
            val input = client.getInputStream()
            val out = client.getOutputStream()
            if (!auth(input, out)) return

            val head = readN(input, 3)
            val cmd = head[1].toInt() and 0xff
            val source = readAddress(input)
            val originalDest = readAddress(input)
            val target = readAddress(input)
            targetText = target.toString()
            proto = if (cmd == 5) "UDP" else "TCP"

            val uid = resolveUid(if (cmd == 5) 17 else 6, source, originalDest)
            app = appName(uid)

            if (!allowed(uid, target)) {
                writeResponse(out, 1)
                TrafficLog.log(app, proto, targetText, "БЛОК", blockReason(uid, target))
                return
            }

            if (cmd == 1) {
                TrafficLog.connectionOpen()
                opened = true
                relayTcp(client, input, out, target, app, targetText, useXray(uid))
            } else if (cmd == 5) {
                TrafficLog.connectionOpen()
                opened = true
                relayUdp(client, input, out, app, useXray(uid))
            } else {
                writeResponse(out, 7)
            }
        } catch (_: EOFException) {
        } catch (e: Exception) {
            Log.d(TAG, "session ended: " + e.message)
        } finally {
            if (opened) TrafficLog.connectionClose()
            try {
                client.close()
            } catch (_: IOException) {
            }
        }
    }

    @Throws(IOException::class)
    private fun auth(input: InputStream, out: OutputStream): Boolean {
        val greeting = readN(input, 2)
        val methodsCount = greeting[1].toInt() and 0xff
        val methods = readN(input, methodsCount)
        var userpass = false
        for (method in methods) {
            if ((method.toInt() and 0xff) == 2) userpass = true
        }
        if ((greeting[0].toInt() and 0xff) != 5 || !userpass) {
            out.write(byteArrayOf(5, 255.toByte()))
            out.flush()
            return false
        }
        out.write(byteArrayOf(5, 2))
        out.flush()

        val version = input.read()
        val userLength = input.read()
        if (version != 1 || userLength <= 0) return false
        val user = readN(input, userLength)
        val passLength = input.read()
        if (passLength <= 0) return false
        val pass = readN(input, passLength)
        val ok = MessageDigest.isEqual(user, token.toByteArray(Charsets.UTF_8)) &&
            MessageDigest.isEqual(pass, token.toByteArray(Charsets.UTF_8))
        out.write(byteArrayOf(1, (if (ok) 0 else 1).toByte()))
        out.flush()
        return ok
    }

    private fun resolveUid(protocol: Int, source: Endpoint, dest: Endpoint): Int {
        return try {
            val local = source.socketAddress()
            val remote = dest.socketAddress()
            cm?.getConnectionOwnerUid(protocol, local, remote) ?: Process.INVALID_UID
        } catch (e: Exception) {
            Process.INVALID_UID
        }
    }

    private fun appName(uid: Int): String {
        if (uid == Process.INVALID_UID) return "неизвестно"
        return try {
            var name = context.packageManager.getNameForUid(uid) ?: return "uid $uid"
            val colon = name.indexOf(':')
            if (colon > 0) name = name.substring(0, colon)
            try {
                context.packageManager
                    .getApplicationLabel(context.packageManager.getApplicationInfo(name, 0))
                    .toString()
            } catch (_: PackageManager.NameNotFoundException) {
                name
            }
        } catch (e: Exception) {
            "uid $uid"
        }
    }

    /** Per-app route: direct, xray (fail-closed if Xray is down) or auto (global Xray switch). */
    @Throws(IOException::class)
    private fun useXray(uid: Int): Boolean {
        val route = rules.routeForUid(uid)
        val active = XrayManager.get(context).active()
        if (RulesStore.ROUTE_DIRECT == route) return false
        if (RulesStore.ROUTE_XRAY == route && !active) throw IOException("Xray не активен для приложения")
        return active
    }

    private fun allowed(uid: Int, target: Endpoint): Boolean {
        if (uid == Process.INVALID_UID && rules.blockUnknownUid()) return false
        if (rules.isBlocked(uid, networkState.wifi(), networkState.mobile())) return false
        return DomainBlocklist.blockedCategory(target.host, rules) == null
    }

    private fun blockReason(uid: Int, target: Endpoint): String {
        if (uid == Process.INVALID_UID) return "UID не определён"
        if (rules.isBlocked(uid, networkState.wifi(), networkState.mobile())) return "правило приложения"
        return DomainBlocklist.blockedCategory(target.host, rules) ?: ""
    }

    @Throws(Exception::class)
    private fun relayTcp(
        client: Socket, clientIn: InputStream, clientOut: OutputStream,
        target: Endpoint, app: String, targetText: String, xray: Boolean,
    ) {
        val upstream = if (xray) connectXrayTcp(target) else connectDirectTcp(target)
        writeResponse(clientOut, 0)
        TrafficLog.log(app, "TCP", targetText, if (xray) "XRAY" else "OK", if (xray) "через Xray" else "")

        val upstreamIn = upstream.getInputStream()
        val upstreamOut = upstream.getOutputStream()
        val downloadThread = Thread(
            { pipe(upstreamIn, clientOut, true, upstream, client) }, "wg-upstream",
        )
        downloadThread.start()
        pipe(clientIn, upstreamOut, false, upstream, client)
        try {
            downloadThread.join(1500)
        } catch (_: InterruptedException) {
        }
    }

    @Throws(Exception::class)
    private fun connectDirectTcp(target: Endpoint): Socket {
        val upstream = Socket()
        protector.protect(upstream)
        upstream.tcpNoDelay = true
        upstream.connect(target.socketAddress(), 10000)
        return upstream
    }

    /** Connects to the Xray loopback SOCKS inbound and asks it for the original target. */
    @Throws(Exception::class)
    private fun connectXrayTcp(target: Endpoint): Socket {
        val port = XrayManager.get(context).socksPort()
        if (port <= 0) throw IOException("Xray SOCKS port unavailable")
        val upstream = Socket()
        protector.protect(upstream)
        upstream.tcpNoDelay = true
        upstream.connect(InetSocketAddress("127.0.0.1", port), 5000)

        val input = upstream.getInputStream()
        val out = upstream.getOutputStream()
        out.write(byteArrayOf(5, 1, 0))
        out.flush()
        val method = readN(input, 2)
        if (method[0].toInt() != 5 || method[1].toInt() != 0) throw IOException("Xray SOCKS auth failed")

        out.write(byteArrayOf(5, 1, 0))
        out.write(target.encoded)
        out.flush()
        val head = readN(input, 4)
        if (head[0].toInt() != 5 || (head[1].toInt() and 0xff) != 0) {
            throw IOException("Xray connect failed, rep=" + (head[1].toInt() and 0xff))
        }
        consumeSocksBindAddress(input, head[3].toInt() and 0xff)
        return upstream
    }

    private fun pipe(input: InputStream, out: OutputStream, download: Boolean, a: Socket, b: Socket) {
        val buffer = ByteArray(32768)
        try {
            var n: Int
            while (input.read(buffer).also { n = it } >= 0) {
                out.write(buffer, 0, n)
                out.flush()
                if (download) TrafficLog.addDown(n.toLong()) else TrafficLog.addUp(n.toLong())
            }
        } catch (_: IOException) {
        } finally {
            try {
                a.close()
            } catch (_: IOException) {
            }
            try {
                b.close()
            } catch (_: IOException) {
            }
        }
    }

    /** Standard SOCKS5 UDP association backed by the Xray loopback inbound. */
    private inner class XrayUdpAssociation constructor(controlOut: OutputStream) {
        val control: Socket
        val udp: DatagramSocket
        val bind: InetSocketAddress
        val reader: Thread

        @Volatile
        var closed = false

        init {
            val port = XrayManager.get(context).socksPort()
            if (port <= 0) throw IOException("Xray SOCKS port unavailable")
            control = Socket()
            protector.protect(control)
            control.tcpNoDelay = true
            control.connect(InetSocketAddress("127.0.0.1", port), 5000)

            val input = control.getInputStream()
            val out = control.getOutputStream()
            out.write(byteArrayOf(5, 1, 0))
            out.flush()
            val method = readN(input, 2)
            if (method[0].toInt() != 5 || method[1].toInt() != 0) throw IOException("Xray SOCKS auth failed")

            out.write(byteArrayOf(5, 3, 0, 1, 0, 0, 0, 0, 0, 0))
            out.flush()
            val head = readN(input, 4)
            if (head[0].toInt() != 5 || (head[1].toInt() and 0xff) != 0) {
                throw IOException("Xray UDP associate failed, rep=" + (head[1].toInt() and 0xff))
            }
            bind = readSocksBindAddress(input, head[3].toInt() and 0xff)

            udp = DatagramSocket()
            protector.protect(udp)
            udp.connect(bind)
            reader = Thread({ udpReader(controlOut) }, "xray-udp-rx")
            reader.start()
        }

        @Throws(IOException::class)
        fun send(endpoint: Endpoint, payload: ByteArray) {
            val packet = ByteArray(3 + endpoint.encoded.size + payload.size)
            packet[2] = 0 // FRAG must be zero; no fragmentation support
            System.arraycopy(endpoint.encoded, 0, packet, 3, endpoint.encoded.size)
            System.arraycopy(payload, 0, packet, 3 + endpoint.encoded.size, payload.size)
            udp.send(DatagramPacket(packet, packet.size, bind))
        }

        private fun udpReader(controlOut: OutputStream) {
            val buffer = ByteArray(65535)
            while (!closed) {
                try {
                    val packet = DatagramPacket(buffer, buffer.size)
                    udp.receive(packet)
                    val length = packet.length
                    if (length < 8 || buffer[0].toInt() != 0 || buffer[1].toInt() != 0 || buffer[2].toInt() != 0) continue
                    val encodedLength = socksEncodedLength(buffer, 3, length)
                    val encoded = ByteArray(encodedLength)
                    System.arraycopy(buffer, 3, encoded, 0, encodedLength)
                    val endpoint = parseAddress(encoded)
                    val payloadLength = length - 3 - encodedLength
                    val payload = ByteArray(payloadLength)
                    System.arraycopy(buffer, 3 + encodedLength, payload, 0, payloadLength)
                    writeUdpFrame(controlOut, endpoint, payload)
                    TrafficLog.addDown(payload.size.toLong())
                } catch (e: IOException) {
                    close()
                }
            }
        }

        fun close() {
            closed = true
            try {
                udp.close()
            } catch (_: Exception) {
            }
            try {
                control.close()
            } catch (_: Exception) {
            }
        }
    }

    private inner class UdpEnd constructor(
        val target: Endpoint,
        controlOut: OutputStream,
    ) {
        val socket: DatagramSocket = DatagramSocket()
        val reader: Thread

        @Volatile
        var closed = false

        init {
            protector.protect(socket)
            socket.connect(target.socketAddress())
            reader = Thread({ udpReader(controlOut) }, "wg-udp-rx")
            reader.start()
        }

        @Throws(IOException::class)
        fun send(data: ByteArray) {
            socket.send(DatagramPacket(data, data.size, target.inetAddress(), target.port))
        }

        private fun udpReader(controlOut: OutputStream) {
            val buffer = ByteArray(65535)
            while (!closed) {
                try {
                    val packet = DatagramPacket(buffer, buffer.size)
                    socket.receive(packet)
                    val payload = ByteArray(packet.length)
                    System.arraycopy(buffer, 0, payload, 0, payload.size)
                    writeUdpFrame(controlOut, target, payload)
                    TrafficLog.addDown(payload.size.toLong())
                } catch (e: IOException) {
                    close()
                }
            }
        }

        fun close() {
            closed = true
            try {
                socket.close()
            } catch (_: Exception) {
            }
        }
    }

    @Throws(Exception::class)
    private fun relayUdp(client: Socket, input: InputStream, out: OutputStream, app: String, useXray: Boolean) {
        writeResponse(out, 0)
        val endpoints = HashMap<String, UdpEnd>()
        var xrayUdp: XrayUdpAssociation? = null
        var logged = false
        try {
            if (useXray) xrayUdp = XrayUdpAssociation(out)
            while (true) {
                val header = readN(input, 3)
                val dataLength = ((header[0].toInt() and 0xff) shl 8) or (header[1].toInt() and 0xff)
                val headerLength = header[2].toInt() and 0xff
                val addressLength = headerLength - 3
                if (addressLength < 3) throw IOException("bad udp frame")
                val encoded = readN(input, addressLength)
                val endpoint = parseAddress(encoded)
                val payload = readN(input, dataLength)
                if (!logged) {
                    TrafficLog.log(app, "UDP", endpoint.toString(), if (useXray) "XRAY" else "OK", if (useXray) "через Xray" else "")
                    logged = true
                }

                val blocked = DomainBlocklist.blockedCategory(endpoint.host, rules)
                if (blocked != null) {
                    TrafficLog.log(app, "UDP", endpoint.toString(), "БЛОК", blocked)
                    continue
                }

                if (useXray) {
                    xrayUdp?.send(endpoint, payload)
                } else {
                    val key = "${endpoint.atype}:${endpoint.host}:${endpoint.port}"
                    var udpEnd = endpoints[key]
                    if (udpEnd == null || udpEnd.closed) {
                        udpEnd = UdpEnd(endpoint, out)
                        endpoints[key] = udpEnd
                    }
                    udpEnd.send(payload)
                }
                TrafficLog.addUp(payload.size.toLong())
            }
        } finally {
            xrayUdp?.close()
            for (entry in endpoints.values) entry.close()
        }
    }

    @Synchronized
    private fun writeUdpFrame(out: OutputStream, endpoint: Endpoint, payload: ByteArray) {
        try {
            val headerLength = 3 + endpoint.encoded.size
            out.write((payload.size ushr 8) and 0xff)
            out.write(payload.size and 0xff)
            out.write(headerLength and 0xff)
            out.write(endpoint.encoded)
            out.write(payload)
            out.flush()
        } catch (_: IOException) {
        }
    }

    @Throws(IOException::class)
    private fun readAddress(input: InputStream): Endpoint {
        val atype = input.read()
        if (atype < 0) throw EOFException()

        if (atype == 1) {
            val address = readN(input, 4)
            val port = ((input.read() and 0xff) shl 8) or (input.read() and 0xff)
            val encoded = ByteArray(7)
            encoded[0] = 1
            System.arraycopy(address, 0, encoded, 1, 4)
            encoded[5] = (port ushr 8).toByte()
            encoded[6] = port.toByte()
            return Endpoint(1, address, InetAddress.getByAddress(address).hostAddress ?: "", port, encoded)
        }

        if (atype == 4) {
            val address = readN(input, 16)
            val port = ((input.read() and 0xff) shl 8) or (input.read() and 0xff)
            val encoded = ByteArray(19)
            encoded[0] = 4
            System.arraycopy(address, 0, encoded, 1, 16)
            encoded[17] = (port ushr 8).toByte()
            encoded[18] = port.toByte()
            return Endpoint(4, address, InetAddress.getByAddress(address).hostAddress ?: "", port, encoded)
        }

        if (atype == 3) {
            val length = input.read()
            if (length <= 0) throw IOException("bad domain")
            val address = readN(input, length)
            val port = ((input.read() and 0xff) shl 8) or (input.read() and 0xff)
            val encoded = ByteArray(4 + length)
            encoded[0] = 3
            encoded[1] = length.toByte()
            System.arraycopy(address, 0, encoded, 2, length)
            encoded[2 + length] = (port ushr 8).toByte()
            encoded[3 + length] = port.toByte()
            return Endpoint(3, address, String(address, Charsets.UTF_8), port, encoded)
        }

        throw IOException("bad address type $atype")
    }

    @Throws(IOException::class)
    private fun parseAddress(encoded: ByteArray): Endpoint {
        val atype = encoded[0].toInt() and 0xff
        if (atype == 1 && encoded.size >= 7) {
            val address = ByteArray(4)
            System.arraycopy(encoded, 1, address, 0, 4)
            val port = ((encoded[5].toInt() and 0xff) shl 8) or (encoded[6].toInt() and 0xff)
            return Endpoint(1, address, InetAddress.getByAddress(address).hostAddress ?: "", port, encoded)
        }
        if (atype == 4 && encoded.size >= 19) {
            val address = ByteArray(16)
            System.arraycopy(encoded, 1, address, 0, 16)
            val port = ((encoded[17].toInt() and 0xff) shl 8) or (encoded[18].toInt() and 0xff)
            return Endpoint(4, address, InetAddress.getByAddress(address).hostAddress ?: "", port, encoded)
        }
        if (atype == 3 && encoded.size >= 4) {
            val length = encoded[1].toInt() and 0xff
            val address = ByteArray(length)
            System.arraycopy(encoded, 2, address, 0, length)
            val port = ((encoded[2 + length].toInt() and 0xff) shl 8) or (encoded[3 + length].toInt() and 0xff)
            return Endpoint(3, address, String(address, Charsets.UTF_8), port, encoded)
        }
        throw IOException("bad encoded address")
    }

    @Throws(IOException::class)
    private fun writeResponse(out: OutputStream, rep: Int) {
        out.write(byteArrayOf(5, rep.toByte(), 0, 1, 0, 0, 0, 0, 0, 0))
        out.flush()
    }

    companion object {
        private const val TAG = "SocksRelay"

        @Throws(IOException::class)
        private fun consumeSocksBindAddress(input: InputStream, atype: Int) {
            when (atype) {
                1 -> readN(input, 4)
                4 -> readN(input, 16)
                3 -> {
                    val length = input.read()
                    if (length <= 0) throw IOException("bad Xray bind address")
                    readN(input, length)
                }
                else -> throw IOException("bad Xray bind type $atype")
            }
            readN(input, 2)
        }

        @Throws(IOException::class)
        private fun readSocksBindAddress(input: InputStream, atype: Int): InetSocketAddress {
            var address: InetAddress = when (atype) {
                1 -> InetAddress.getByAddress(readN(input, 4))
                4 -> InetAddress.getByAddress(readN(input, 16))
                3 -> {
                    val length = input.read()
                    if (length <= 0) throw IOException("bad Xray bind address")
                    InetAddress.getByName(String(readN(input, length), Charsets.UTF_8))
                }
                else -> throw IOException("bad Xray bind type $atype")
            }
            val port = ((input.read() and 0xff) shl 8) or (input.read() and 0xff)
            if (address.isAnyLocalAddress) address = InetAddress.getByName("127.0.0.1")
            return InetSocketAddress(address, port)
        }

        @Throws(IOException::class)
        private fun socksEncodedLength(data: ByteArray, offset: Int, available: Int): Int {
            if (available <= offset) throw IOException("short socks udp packet")
            val atype = data[offset].toInt() and 0xff
            val length = when (atype) {
                1 -> 7
                4 -> 19
                3 -> {
                    if (available <= offset + 1) throw IOException("short socks domain")
                    4 + (data[offset + 1].toInt() and 0xff)
                }
                else -> throw IOException("bad socks udp atype $atype")
            }
            if (available < offset + length) throw IOException("truncated socks udp address")
            return length
        }

        @Throws(IOException::class)
        private fun readN(input: InputStream, length: Int): ByteArray {
            val result = ByteArray(length)
            var offset = 0
            while (offset < length) {
                val read = input.read(result, offset, length - offset)
                if (read < 0) throw EOFException()
                offset += read
            }
            return result
        }
    }
}
