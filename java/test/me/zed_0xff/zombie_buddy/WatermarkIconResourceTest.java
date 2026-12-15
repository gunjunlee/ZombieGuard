package me.zed_0xff.zombie_buddy;

import static org.junit.jupiter.api.Assertions.*;

import javax.imageio.ImageIO;
import org.junit.jupiter.api.Test;

class WatermarkIconResourceTest {
    @Test
    void watermarkIconDecodesFromClasspathRoot() throws Exception {
        try (var stream = Watermark.class.getClassLoader().getResourceAsStream("zb_icon.png")) {
            assertNotNull(stream);
            var icon = ImageIO.read(stream);
            assertNotNull(icon);
            assertEquals(128, icon.getWidth());
            assertEquals(128, icon.getHeight());
        }
    }
}
