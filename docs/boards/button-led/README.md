# Button LED: first board to build

> **This board has not been built or tested.** Only the design was checked: KiCad
> found no DRC or ERC errors and no open connections. Every measured value below is
> still empty.

A coin cell, a push button, a resistor and an LED. The LED is on while the button
is pressed. All parts are through-hole and can be soldered by hand.

Project: `samples/Examples/Button LED`. In the app: Open project, then the example
**Button LED**. It opens as your own copy.

## What to order

Board: use **Manufacturing ZIP** in the app and upload that file. 2 layers,
60 x 36 mm, 1.6 mm FR-4, 1 oz copper. Any colour and any finish will do.

| Ref | Part | Footprint | Check before you buy |
| --- | --- | --- | --- |
| BT1 | Keystone 103 holder for a 20 mm coin cell | Battery:BatteryHolder_Keystone_103_1x20mm | Pins 20.49 mm apart |
| (cell) | CR2032, 3 V | none | Fits the holder |
| SW1 | 6 x 6 mm push button, through-hole | Button_Switch_THT:SW_PUSH_6mm | Pins 6.5 x 4.5 mm apart |
| R1 | 330 ohm, 5 %, 1/4 W, axial | Resistor_THT:R_Axial_DIN0207_L6.3mm_D2.5mm_P7.62mm_Horizontal | Body 6.3 mm long, legs bent to 7.62 mm |
| D1 | Red LED, 5 mm | LED_THT:LED_D5.0mm | Forward voltage 2.2 V or less |

Order 2 or 3 of each small part. Print the board at 1:1 on paper and lay the parts
on it before you order the board.

**Keep coin cells away from children.** A swallowed cell can kill within hours.

## Before assembly

1. Compare the board with the 3D view: outline, holes, text.
2. Check with a multimeter that BT1 + and BT1 − are not connected.

## Assembly

1. R1. Either way round.
2. SW1. It fits in two directions, and both are right.
3. D1. The short leg (cathode, K) goes into the square pad 1.
4. BT1 last, because it is the tallest. The + side goes to pad 1.
5. Cut the legs. Look for solder bridges and dull joints.

## Test plan

Write each result into the table. Stop at the first result that is out of range.

1. Without a cell, measure the resistance from BT1 + to BT1 −, button open and then
   pressed. Use the 20 kilohm range or higher. Neither may be a short circuit.
2. Measure R1 on its own two legs.
3. Measure the cell alone.
4. Insert the cell with + up as marked on the holder. The LED must stay off.
5. Press the button. The LED must light, and go off when released.
6. Hold the button. Measure the voltage across R1. Current = voltage / 330 ohm.
7. Measure the voltage across D1 while the button is pressed.
8. Hold the button for 60 seconds. R1 and D1 must not become noticeably warm.

Expected current: (3.0 V − LED voltage) / 330 ohm. With a red LED of 1.8 to 2.2 V
that is about 2.4 to 3.6 mA. This is a calculation, not a measurement.

## Measurements

Board number: ______  Date: ______  Built by: ______  Multimeter: ______

| Step | What | Expected | Measured | Pass |
| --- | --- | --- | --- | --- |
| 1 | BT1 + to −, button open | no connection | | |
| 1 | BT1 + to −, button pressed | not a short circuit | | |
| 2 | R1 | 314 to 347 ohm | | |
| 3 | Cell alone | 2.8 to 3.3 V | | |
| 4 | LED, button open | off | | |
| 5 | LED, button pressed | on | | |
| 6 | Voltage across R1 | 0.8 to 1.2 V | | |
| 6 | Calculated current | 2.4 to 3.6 mA | | |
| 7 | Voltage across D1 | 1.8 to 2.2 V | | |
| 8 | Temperature after 60 s | not warm | | |

## Problems found

Write down everything that did not fit, was hard to solder or looked different from
the 3D view. Each one is a possible fix for the design rules or the part library.

| What | Where | Proposed fix |
| --- | --- | --- |
| | | |
