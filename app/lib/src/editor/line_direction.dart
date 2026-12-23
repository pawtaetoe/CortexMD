// A line's reading direction, from its first strong character, as the Unicode bidi
// algorithm picks a paragraph's. No Unicode tables ship with the app, so only the
// right-to-left scripts' ranges are listed, plus the common neutrals.
import 'package:flutter/widgets.dart';

// Right-to-left, or null when the line has no strong character (empty, digits, emoji).
TextDirection? lineDirection(String text) {
  for (final rune in text.runes) {
    if (_rightToLeft(rune)) return TextDirection.rtl;
    if (!_neutral(rune)) return TextDirection.ltr;
  }
  return null;
}

// Hebrew, Arabic, Syriac, Thaana, NKo and their extensions and presentation forms.
bool _rightToLeft(int rune) =>
    (rune >= 0x0590 && rune <= 0x08FF) ||
    (rune >= 0xFB1D && rune <= 0xFDFF) ||
    (rune >= 0xFE70 && rune <= 0xFEFF) ||
    (rune >= 0x10800 && rune <= 0x10FFF) ||
    (rune >= 0x1E800 && rune <= 0x1EFFF);

// Characters with no direction of their own: ASCII non-letters, Latin-1 signs, combining
// marks, punctuation and symbol blocks, the atom placeholder, and emoji.
bool _neutral(int rune) =>
    (rune < 0x80 && !_asciiLetter(rune)) ||
    (rune >= 0x80 && rune <= 0xBF) ||
    rune == 0xD7 ||
    rune == 0xF7 ||
    (rune >= 0x0300 && rune <= 0x036F) ||
    (rune >= 0x2000 && rune <= 0x2BFF) ||
    (rune >= 0x3000 && rune <= 0x303F) ||
    (rune >= 0xFE00 && rune <= 0xFE0F) ||
    rune == 0xFFFC ||
    (rune >= 0x1F000 && rune <= 0x1FAFF);

bool _asciiLetter(int rune) => (rune >= 0x41 && rune <= 0x5A) || (rune >= 0x61 && rune <= 0x7A);
