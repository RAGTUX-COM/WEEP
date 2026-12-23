// Shapes for the colour probe. TODO: more
package demo

import kotlin.math.PI
import java.util.ArrayList as JList

/**
 * A shape with an area.
 * @param T the unit
 */
interface Shape<T : Number> {
    fun area(): Double
    val label: String get() = "shape"
}

typealias Namer = (Int) -> String

enum class Color { RED, GREEN, BLUE }

data class Point(val x: Int, val y: Int)

sealed class Result
object Empty : Result()

const val LIMIT = 10

@Suppress("unused")
open class Square(private val side: Double) : Shape<Int> {
    var tags: MutableList<String> = mutableListOf()
    lateinit var name: String

    companion object {
        var count = 0
        fun <T> first(items: Array<T>): T? = if (items.isNotEmpty()) items[0] else null
    }

    init {
        count++
    }

    override fun area(): Double {
        return side * side
    }
}

fun Square.twice(): Double = area() * 2

suspend fun wait(ms: Long) {}

fun main(args: Array<String>) {
    val square = Square(2.5)
    var big = 0x1FL + 1_000
    val c = 'x'
    val ok = true && !false
    val text = "area: ${square.area()} $big\n"
    val block = """
        two
        lines"""
    val namer: Namer = { index -> "n" + index }
    val numbers = intArrayOf(1, 2, 3)
    for (n in numbers) {
        if (n > LIMIT) break
        println(text + n + PI)
    }
    when (Color.RED) {
        Color.RED -> Square.count += 1
        else -> {}
    }
    try {
        val o: Any = namer
        if (o is Function1<*, *>) o.hashCode()
        val p = o as? Point ?: Point(1, 2)
    } catch (e: RuntimeException) {
        throw IllegalStateException(e)
    } finally {
        /* block comment */
    }
    loop@ for (i in 0..2) { continue@loop }
    val nothing = null
    this@main
}
