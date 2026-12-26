# Your first board in 5 minutes

You draw a battery, a resistor and an LED, turn the drawing into a board, route
it and let KiCad check it. No agent is needed. The app can guide you through the
same steps: press Ctrl+Shift+P and choose **Start the 5-minute tutorial**. A strip
above the canvas shows one step at a time and moves on by itself when the step is
done. Closing it loses nothing. Starting it again continues where the open
project stands.

KiCad 10 must be installed. KiCad checks the project each time it is saved.

1. **Start a new project.** Open project, then New project. Give it a name and
   click Create project.
2. **Place three parts.** Show the Schematic. Click Library, choose Battery, click
   Place on schematic, then click on the sheet. Do the same with Resistor and LED.
   Leave some room between the parts. R turns the selected part.
3. **Set the resistor to 330 ohm.** Click the resistor. Type 330 as its value in
   the Inspector on the right and click Set. It limits the current through the LED.
4. **Wire the circuit.** Click Wire, then a pin, then the pin to join it to. Click
   an empty place in between to make a corner. You need three wires:
   - battery + (pin 1) to one side of the resistor
   - the other side of the resistor to LED A (pin 2, the plus side)
   - LED K (pin 1, the minus side) to battery − (pin 2)
5. **Save the schematic.** Click Save project. KiCad checks the circuit first, and
   lists any errors after saving. Fix them and save again.
6. **Create the board.** Show the PCB and click Create layout. Each symbol becomes
   a real part with pads, placed for you.
7. **Route the tracks.** Thin lines show which pads belong together. Click Route,
   then a pad, then the other pad of its net. Do this for all three nets. A track
   must not touch a pad of another net: click corners to go around it. Ctrl+Z takes
   a track back.
8. **Check and save the board.** Click Save project. KiCad checks distances, holes
   and open connections. If something is wrong, the message says what and where.
   Undo with Ctrl+Z, route it again and save again.
9. **Look at it in 3D.** Click 3D and drag to turn the board.

The result is a checked project, not a tested product. Before you order a board,
compare each part you buy with its footprint. **Manufacturing ZIP** makes the files
for a manufacturer. The start window also has finished examples to look at, and
[WORKSPACE.md](WORKSPACE.md) explains every tool.
