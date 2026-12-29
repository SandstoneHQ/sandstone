package com.usesandstone.sandstone

import java.util.TimeZone

/** Prints what the phone would say, for `tests/reminders.rs`. */
fun main(args: Array<String>) {
    val zone = TimeZone.getTimeZone(args[1])
    val all = Plan.read(java.io.File(args[0]).readText(), zone)
    println(all.joinToString(" ") { (it.at / 1000).toString() })
    val (due, next) = Plan.split(all, args[2].toLong() * 1000, args[3].toLong() * 1000)
    println(due.joinToString("|") { it.title } + " then " + (next?.div(1000) ?: "nothing"))
    println(Plan.kept(Plan.keep(all)) == all)
}
