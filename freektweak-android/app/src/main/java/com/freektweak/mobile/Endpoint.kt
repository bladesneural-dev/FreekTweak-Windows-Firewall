package com.freektweak.mobile

import java.net.InetAddress
import java.net.InetSocketAddress

internal class Endpoint(
    val atype: Int,
    val addressBytes: ByteArray,
    val host: String,
    val port: Int,
    val encoded: ByteArray,
) {
    fun isIp() = atype == 1 || atype == 4

    fun inetAddress(): InetAddress =
        if (isIp()) InetAddress.getByAddress(addressBytes) else InetAddress.getByName(host)

    fun socketAddress() = InetSocketAddress(inetAddress(), port)

    override fun toString() = "$host:$port"
}
