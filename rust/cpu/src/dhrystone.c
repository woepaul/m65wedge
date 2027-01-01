// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
// Around the unchanged Dhrystone 2.1, whose main, printf and scanf are called dhry_* here (build.rs): answers its question for the
// number of runs, and compares the values it prints with what it says they should be.
#include <stdarg.h>
#include <string.h>

int dhry_main(void);
extern long Begin_Time, End_Time;

static int runs, right, wrong;
static int number;       // the value printed last, for %d and %c
static const char *text; // for %s

int dhry_scanf(const char *format, ...) {
  va_list args;
  va_start(args, format);
  *va_arg(args, int *) = runs;
  va_end(args);
  return 1;
}

// "Int_Glob:            %d\n", and then "        should be:   %d\n", or the value itself in the text
int dhry_printf(const char *format, ...) {
  static const char should[] = "        should be:   ";
  const char *value = strchr(format, '%');
  va_list args;
  va_start(args, format);
  if (!strncmp(format, should, sizeof should - 1)) {
    const char *want = format + sizeof should - 1;
    int same;
    if (value)
      same = va_arg(args, int) == number;
    else if (*want == 'N') // Number_Of_Runs + 10
      same = number == runs + 10;
    else if (*want == '(') // implementation-dependent
      same = 1;
    else
      same = !strncmp(want, text, strlen(text)) && want[strlen(text)] == '\n';
    if (same)
      right++;
    else
      wrong++;
  } else if (value && value[1] == 's')
    text = va_arg(args, const char *);
  else if (value && (value[1] == 'd' || value[1] == 'c'))
    number = va_arg(args, int);
  va_end(args);
  return 0;
}

// The time for so many runs in microseconds; 0: a result was wrong
unsigned dhrystone(int n) {
  runs = n;
  right = wrong = 0;
  dhry_main();
  return right == 22 && !wrong ? End_Time - Begin_Time : 0;
}
