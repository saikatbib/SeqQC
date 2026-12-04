nextflow.enable.dsl = 2

import groovy.json.JsonSlurper
import java.nio.file.Paths

process INSPECT_INPUT {
    tag { input_id }
    cpus params.cpus
    memory "${params.memory_mib * 1024L * 1024L} B"
    time "${params.wall_minutes} min"
    maxForks params.max_parallel_tasks
    publishDir "${params.results_dir}/inventory", mode: 'copy'

    input:
    tuple val(input_id), val(kind), val(expected_bytes), path(source_file, stageAs: 'payload.data')
    path helper, stageAs: 'inspect_input.py'
    val hash_flag

    output:
    path "${input_id}.json", emit: inventory

    script:
    """
    python3 inspect_input.py --input payload.data --id ${input_id} --kind ${kind} --expected-size ${expected_bytes} --sha256 ${hash_flag} --output ${input_id}.json
    """
}

workflow {
    if (!(params.compute_sha256 instanceof Boolean)) error 'compute_sha256 must be a JSON boolean'
    def root = file(params.input_root, glob: false, checkIfExists: true).toRealPath()
    if (!java.nio.file.Files.isDirectory(root)) error 'input_root must be a directory'
    def manifest = new JsonSlurper().parse(file(params.manifest, glob: false, checkIfExists: true).toFile())
    if (manifest.schema_version != '1.0.0' || !(manifest.inputs instanceof List) || manifest.inputs.isEmpty() || manifest.inputs.size() > 100000) error 'Invalid input manifest'
    def ids = new HashSet()
    def paths = new HashSet()
    def records = manifest.inputs.collect { row ->
        if (!(row.input_id instanceof String) || !(row.input_id ==~ /input_[0-9]{6}/) || !ids.add(row.input_id)) error 'Unsafe or duplicated input ID'
        if (!(row.kind in ['fastq', 'bam', 'cram']) || !(row.expected_bytes instanceof Number) || !(row.expected_bytes.toString() ==~ /[0-9]+/)) error 'Invalid input kind or byte count'
        if (!(row.relative_path instanceof String) || row.relative_path.contains('\\') || (row.relative_path =~ /[\x00-\x1f\x7f]/)) error 'Unsupported input path'
        def parts = row.relative_path.split('/', -1)
        if (parts.any { it in ['', '.', '..'] }) error 'Input must be a relative descendant'
        def relative = Paths.get(row.relative_path)
        if (relative.isAbsolute()) error 'Absolute input paths are not allowed in the manifest'
        def source = root.resolve(relative).toRealPath()
        if (!source.startsWith(root) || !java.nio.file.Files.isRegularFile(source) || !paths.add(source)) error 'Input escapes root, is duplicated or is not a regular file'
        tuple(row.input_id, row.kind, row.expected_bytes.toString(), file(source.toString(), glob: false, checkIfExists: true))
    }
    INSPECT_INPUT(Channel.fromList(records), file("${projectDir}/scripts/inspect_input.py", glob: false), params.compute_sha256 ? 1 : 0)
    // Extend this workflow with validated scientific modules consuming the inputs
    // or INSPECT_INPUT.out.inventory. Pairing proposals have not been confirmed.
}
