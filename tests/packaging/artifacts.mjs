import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

const FORBIDDEN_DLL_PATTERN =
    /^(cuda|cudart|cublas|cudnn|cufft|curand|cusolver|cusparse|npp|nvcuda|nvrtc|nvjitlink|whisper|ggml|onnxruntime|sherpa-onnx).*\.dll$/i;

function readCString(buffer, offset) {
    if (offset < 0 || offset >= buffer.length) {
        throw new Error(`Invalid PE string offset: ${offset}`);
    }
    let end = offset;
    while (end < buffer.length && buffer[end] !== 0) {
        end += 1;
    }
    return buffer.subarray(offset, end).toString("ascii");
}

function readPeImports(buffer) {
    if (buffer.length < 0x40 || buffer.readUInt16LE(0) !== 0x5a4d) {
        throw new Error(
            "Binary is not a valid PE executable (missing MZ header).",
        );
    }

    const peOffset = buffer.readUInt32LE(0x3c);
    if (
        peOffset + 24 > buffer.length ||
        buffer.readUInt32LE(peOffset) !== 0x00004550
    ) {
        throw new Error(
            "Binary is not a valid PE executable (missing PE signature).",
        );
    }

    const coffOffset = peOffset + 4;
    const sectionCount = buffer.readUInt16LE(coffOffset + 2);
    const optionalHeaderSize = buffer.readUInt16LE(coffOffset + 16);
    const optionalOffset = coffOffset + 20;
    const magic = buffer.readUInt16LE(optionalOffset);

    let dataDirectoryOffset;
    let dataDirectoryCount;
    let imageBase;
    if (magic === 0x10b) {
        imageBase = BigInt(buffer.readUInt32LE(optionalOffset + 28));
        dataDirectoryCount = buffer.readUInt32LE(optionalOffset + 92);
        dataDirectoryOffset = optionalOffset + 96;
    } else if (magic === 0x20b) {
        imageBase = buffer.readBigUInt64LE(optionalOffset + 24);
        dataDirectoryCount = buffer.readUInt32LE(optionalOffset + 108);
        dataDirectoryOffset = optionalOffset + 112;
    } else {
        throw new Error(
            `Unsupported PE optional header magic: 0x${magic.toString(16)}`,
        );
    }

    const sections = [];
    const sectionTableOffset = optionalOffset + optionalHeaderSize;
    for (let index = 0; index < sectionCount; index += 1) {
        const offset = sectionTableOffset + index * 40;
        sections.push({
            virtualSize: buffer.readUInt32LE(offset + 8),
            virtualAddress: buffer.readUInt32LE(offset + 12),
            rawSize: buffer.readUInt32LE(offset + 16),
            rawPointer: buffer.readUInt32LE(offset + 20),
        });
    }

    function rvaToOffset(rva) {
        for (const section of sections) {
            const span = Math.max(section.virtualSize, section.rawSize);
            if (
                rva >= section.virtualAddress &&
                rva < section.virtualAddress + span
            ) {
                return section.rawPointer + (rva - section.virtualAddress);
            }
        }
        throw new Error(
            `Unable to map PE RVA 0x${rva.toString(16)} to file offset.`,
        );
    }

    const imports = new Map();
    const recordImport = (name) => {
        if (!name) return;
        const key = name.toLowerCase();
        if (!imports.has(key)) imports.set(key, name);
    };

    if (dataDirectoryCount > 1) {
        const importRva = buffer.readUInt32LE(dataDirectoryOffset + 8);
        if (importRva !== 0) {
            let offset = rvaToOffset(importRva);
            while (offset + 20 <= buffer.length) {
                const originalFirstThunk = buffer.readUInt32LE(offset);
                const nameRva = buffer.readUInt32LE(offset + 12);
                const firstThunk = buffer.readUInt32LE(offset + 16);
                if (
                    originalFirstThunk === 0 &&
                    nameRva === 0 &&
                    firstThunk === 0
                )
                    break;
                if (nameRva !== 0) {
                    recordImport(readCString(buffer, rvaToOffset(nameRva)));
                }
                offset += 20;
            }
        }
    }

    if (dataDirectoryCount > 13) {
        const delayImportRva = buffer.readUInt32LE(
            dataDirectoryOffset + 13 * 8,
        );
        if (delayImportRva !== 0) {
            let offset = rvaToOffset(delayImportRva);
            while (offset + 32 <= buffer.length) {
                const attributes = buffer.readUInt32LE(offset);
                const nameField = buffer.readUInt32LE(offset + 4);
                const moduleHandle = buffer.readUInt32LE(offset + 8);
                if (attributes === 0 && nameField === 0 && moduleHandle === 0)
                    break;
                if (nameField !== 0) {
                    const nameRva =
                        (attributes & 1) !== 0
                            ? nameField
                            : Number(BigInt(nameField) - imageBase);
                    recordImport(readCString(buffer, rvaToOffset(nameRva)));
                }
                offset += 32;
            }
        }
    }

    return [...imports.values()].sort((a, b) =>
        a.toLowerCase().localeCompare(b.toLowerCase()),
    );
}

const { values } = parseArgs({
    options: {
        binary: { type: "string", default: "target/release/scrybe.exe" },
    },
});

const root = fileURLToPath(new URL("../../", import.meta.url));
const binaryPath = resolve(root, values.binary);
const imports = readPeImports(readFileSync(binaryPath));

if (imports.length === 0) {
    throw new Error(`No PE DLL imports found in ${binaryPath}.`);
}

const forbidden = imports.filter((dll) => FORBIDDEN_DLL_PATTERN.test(dll));
if (forbidden.length > 0) {
    throw new Error(
        `Unexpected GPU, Whisper, or external ASR DLL imports in ${binaryPath}: ${forbidden.join(", ")}`,
    );
}

console.log(
    `Verified static CPU Windows binary (${binaryPath}) — ${imports.length} OS DLL imports, 0 forbidden DLLs:`,
);
for (const dll of imports) {
    console.log(`  ${dll}`);
}
