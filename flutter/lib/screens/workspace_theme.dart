// H-10：design/matia-ui README §四 的 12 个主题 token（素瓷纸面 + 唯一钴蓝）。
import 'package:flutter/material.dart';

const Color kMatiaCanvas = Color(0xFFF0F0EB);
const Color kMatiaSide = Color(0xFFF6F6F3);
const Color kMatiaSurface = Color(0xFFFFFFFF);
const Color kMatiaInk = Color(0xFF141413);
const Color kMatiaMuted = Color(0xFF57564F);
const Color kMatiaFaint = Color(0xFF6B6A63);
const Color kMatiaLine = Color(0xFFE4E4DF);
const Color kMatiaLine2 = Color(0xFFD6D6D0);
const Color kMatiaAccent = Color(0xFF1D4ED8);
const Color kMatiaAccentSoft = Color(0xFFDCE5FB);
const Color kMatiaOk = Color(0xFF15803D);
const Color kMatiaWarn = Color(0xFFB45309);

ThemeData matiaTheme() {
  return ThemeData(
    useMaterial3: true,
    scaffoldBackgroundColor: kMatiaCanvas,
    colorScheme: ColorScheme.fromSeed(
      seedColor: kMatiaAccent,
      primary: kMatiaAccent,
      surface: kMatiaSurface,
    ),
    dividerColor: kMatiaLine,
    textTheme: const TextTheme(
      bodyMedium: TextStyle(fontSize: 13, color: kMatiaInk),
      bodySmall: TextStyle(fontSize: 12, color: kMatiaMuted),
      titleMedium: TextStyle(
        fontSize: 15,
        color: kMatiaInk,
        fontWeight: FontWeight.w600,
      ),
    ),
  );
}
