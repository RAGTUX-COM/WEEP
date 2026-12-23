// Shapes for the colour probe. TODO: more
package demo;

import java.util.ArrayList;
import java.util.List;
import static java.lang.Math.PI;

/**
 * A shape with an area.
 * @param <T> the unit
 */
public interface Shape<T extends Number> {
    double area();

    default String label() {
        return "shape";
    }
}

@FunctionalInterface
interface Namer {
    String name(int index);
}

enum Color { RED, GREEN, BLUE }

record Point(int x, int y) {}

public final class Square implements Shape<Integer> {
    private static final int LIMIT = 10;
    public static int count = 0;
    private final double side;
    protected List<String> tags = new ArrayList<>();

    public Square(double side) {
        this.side = side;
        count++;
    }

    @Override
    public double area() {
        return side * side;
    }

    @Deprecated(since = "1.2")
    static <T> T first(T[] items) {
        return items.length > 0 ? items[0] : null;
    }

    public static void main(String[] args) throws Exception {
        var square = new Square(2.5);
        long big = 0x1FL + 1_000;
        char c = 'x';
        boolean ok = true && !false;
        String text = "area: %s\n" + square.area();
        String block = """
            two
            lines""";
        Namer namer = index -> "n" + index;
        int[] numbers = {1, 2, 3};
        for (int n : numbers) {
            if (n > LIMIT) break;
            System.out.println(text + n + PI);
        }
        switch (Color.RED) {
            case RED -> count += 1;
            default -> { }
        }
        try {
            Object o = (Object) namer;
            if (o instanceof Namer nm) nm.name(1);
        } catch (RuntimeException | Error e) {
            throw new IllegalStateException(e);
        } finally {
            /* block comment */
        }
    }
}
