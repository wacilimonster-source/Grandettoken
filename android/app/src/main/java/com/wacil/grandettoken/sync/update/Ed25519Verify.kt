package com.wacil.grandettoken.sync.update

import java.math.BigInteger
import java.security.MessageDigest

/**
 * 零外部依赖的 RFC 8032 严格 Ed25519 验签（仅验签，不生成密钥），替代数 MB 的 BouncyCastle 运行时依赖。
 *
 * 严格校对：公钥 32 字节、签名 64 字节、`S < L` 防延展、点坐标规范编码（`y < p`、非规范 `-0` 拒绝）、
 * 拒绝恒等点与全部 8 个小阶点（`[8]A == O` / `[8]R == O`），以及群等式 `[S]B == R + [k]A`。
 */
internal object Ed25519Verify {
    const val PUBLIC_KEY_BYTES = 32
    const val SIGNATURE_BYTES = 64

    // p = 2^255 - 19
    private val P: BigInteger = BigInteger.ONE.shiftLeft(255).subtract(BigInteger.valueOf(19))

    // L = 2^252 + 27742317777372353535851937790883648493
    private val L: BigInteger =
        BigInteger.ONE.shiftLeft(252).add(BigInteger("27742317777372353535851937790883648493"))

    // d = -121665 / 121666 mod p
    private val D: BigInteger =
        BigInteger.valueOf(-121665).multiply(BigInteger.valueOf(121666).modInverse(P)).mod(P)

    private val D2: BigInteger = D.shiftLeft(1).mod(P)

    // sqrt(-1) mod p = 2^((p - 1) / 4) mod p
    private val SQRT_M1: BigInteger =
        BigInteger.valueOf(2).modPow(P.subtract(BigInteger.ONE).shiftRight(2), P)

    // (p - 5) / 8
    private val P_MINUS_5_DIV_8: BigInteger =
        P.subtract(BigInteger.valueOf(5)).shiftRight(3)

    private val TWO: BigInteger = BigInteger.valueOf(2)

    private data class Point(
        val x: BigInteger,
        val y: BigInteger,
        val z: BigInteger,
        val t: BigInteger,
    )

    private val IDENTITY = Point(BigInteger.ZERO, BigInteger.ONE, BigInteger.ONE, BigInteger.ZERO)

    // 基点 B: y = 4/5 mod p, x 为偶数正平方根
    private val BASE: Point by lazy {
        val by = BigInteger.valueOf(4).multiply(BigInteger.valueOf(5).modInverse(P)).mod(P)
        val bx = recoverX(by, signBit = false)
            ?: error("Ed25519 base point recovery failed")
        Point(bx, by, BigInteger.ONE, bx.multiply(by).mod(P))
    }

    fun isValidPublicKey(publicKey: ByteArray): Boolean {
        if (publicKey.size != PUBLIC_KEY_BYTES) return false
        val point = decodePoint(publicKey) ?: return false
        return !isLowOrder(point)
    }

    fun verify(publicKey: ByteArray, message: ByteArray, signature: ByteArray): Boolean {
        if (publicKey.size != PUBLIC_KEY_BYTES || signature.size != SIGNATURE_BYTES) return false
        val rBytes = signature.copyOfRange(0, 32)
        val sBytes = signature.copyOfRange(32, 64)
        val s = decodeLittleEndian(sBytes)
        if (s >= L) return false

        val aPoint = decodePoint(publicKey) ?: return false
        if (isLowOrder(aPoint)) return false
        val rPoint = decodePoint(rBytes) ?: return false
        if (isLowOrder(rPoint)) return false

        val digest = MessageDigest.getInstance("SHA-512").apply {
            update(rBytes)
            update(publicKey)
            update(message)
        }.digest()
        val k = decodeLittleEndian(digest).mod(L)

        val lhs = scalarMul(BASE, s)
        val rhs = add(rPoint, scalarMul(aPoint, k))
        return pointsEqual(lhs, rhs)
    }

    /** 检查点是否属于 8 阶挠子群（含恒等点与全部小阶点：`[8]P == IDENTITY`）。 */
    private fun isLowOrder(p: Point): Boolean {
        val p2 = add(p, p)
        val p4 = add(p2, p2)
        val p8 = add(p4, p4)
        return pointsEqual(p8, IDENTITY)
    }

    private fun decodeLittleEndian(bytes: ByteArray): BigInteger {
        val be = ByteArray(bytes.size)
        for (i in bytes.indices) {
            be[bytes.size - 1 - i] = bytes[i]
        }
        return BigInteger(1, be)
    }

    private fun decodePoint(encoded: ByteArray): Point? {
        if (encoded.size != 32) return null
        val signBit = (encoded[31].toInt() and 0x80) != 0
        val yBytes = encoded.copyOf()
        yBytes[31] = (yBytes[31].toInt() and 0x7F).toByte()
        val y = decodeLittleEndian(yBytes)
        if (y >= P) return null
        val x = recoverX(y, signBit) ?: return null
        return Point(x, y, BigInteger.ONE, x.multiply(y).mod(P))
    }

    private fun recoverX(y: BigInteger, signBit: Boolean): BigInteger? {
        val y2 = y.multiply(y).mod(P)
        val u = y2.subtract(BigInteger.ONE).mod(P)
        val v = D.multiply(y2).add(BigInteger.ONE).mod(P)
        val v3 = v.multiply(v).mod(P).multiply(v).mod(P)
        val v7 = v3.multiply(v3).mod(P).multiply(v).mod(P)
        var x = u.multiply(v3).mod(P).multiply(u.multiply(v7).mod(P).modPow(P_MINUS_5_DIV_8, P)).mod(P)

        val vx2 = v.multiply(x).mod(P).multiply(x).mod(P)
        if (vx2 != u) {
            if (vx2 == P.subtract(u).mod(P)) {
                x = x.multiply(SQRT_M1).mod(P)
            } else {
                return null
            }
        }
        if (x == BigInteger.ZERO && signBit) return null
        if (x.testBit(0) != signBit) {
            x = P.subtract(x).mod(P)
        }
        return x
    }

    private fun add(p1: Point, p2: Point): Point {
        val a = p1.y.subtract(p1.x).multiply(p2.y.subtract(p2.x)).mod(P)
        val b = p1.y.add(p1.x).multiply(p2.y.add(p2.x)).mod(P)
        val c = p1.t.multiply(D2).mod(P).multiply(p2.t).mod(P)
        val d = p1.z.multiply(TWO).multiply(p2.z).mod(P)
        val e = b.subtract(a).mod(P)
        val f = d.subtract(c).mod(P)
        val g = d.add(c).mod(P)
        val h = b.add(a).mod(P)
        return Point(
            x = e.multiply(f).mod(P),
            y = g.multiply(h).mod(P),
            z = f.multiply(g).mod(P),
            t = e.multiply(h).mod(P),
        )
    }

    private fun scalarMul(point: Point, scalar: BigInteger): Point {
        var acc = IDENTITY
        var addend = point
        var k = scalar
        while (k.signum() > 0) {
            if (k.testBit(0)) {
                acc = add(acc, addend)
            }
            addend = add(addend, addend)
            k = k.shiftRight(1)
        }
        return acc
    }

    private fun pointsEqual(p1: Point, p2: Point): Boolean {
        val xEq = p1.x.multiply(p2.z).subtract(p2.x.multiply(p1.z)).mod(P) == BigInteger.ZERO
        val yEq = p1.y.multiply(p2.z).subtract(p2.y.multiply(p1.z)).mod(P) == BigInteger.ZERO
        return xEq && yEq
    }
}
