package com.waizusora.flowery.build;

import org.gradle.api.DefaultTask;
import org.gradle.api.file.DirectoryProperty;
import org.gradle.api.tasks.OutputDirectory;
import org.gradle.api.tasks.TaskAction;

import java.io.IOException;
import java.io.InputStream;
import java.net.URL;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;

public abstract class DownloadInterFont extends DefaultTask {
    private static final String FONT_URL =
            "https://raw.githubusercontent.com/google/fonts/dbfdcd6cf817c18d0ea706577a40d9c490f2d821/ofl/inter/Inter%5Bopsz%2Cwght%5D.ttf";

    @OutputDirectory
    public abstract DirectoryProperty getOutputDirectory();

    @TaskAction
    public void download() throws IOException {
        Path destination = getOutputDirectory().file("font/inter.ttf").get().getAsFile().toPath();
        if (Files.isRegularFile(destination) && Files.size(destination) > 100_000) {
            return;
        }

        Files.createDirectories(destination.getParent());
        Path temporary = destination.resolveSibling(destination.getFileName() + ".download");
        try {
            URL source = new URL(FONT_URL);
            try (InputStream input = source.openStream()) {
                Files.copy(input, temporary, StandardCopyOption.REPLACE_EXISTING);
            }
            if (Files.size(temporary) <= 100_000) {
                throw new IOException("Downloaded Inter font is unexpectedly small.");
            }
            Files.move(temporary, destination, StandardCopyOption.REPLACE_EXISTING);
        } finally {
            Files.deleteIfExists(temporary);
        }
    }
}
