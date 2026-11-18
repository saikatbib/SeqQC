import { validateReportFile } from './check-schemas.mjs';
if (!process.argv[2]) throw new Error('Pass a generated report.json');
const report = await validateReportFile(process.argv[2]);
if (!report.methods.some(method => method.id === 'seqqc.fastq-descriptive-phred33')) throw new Error('Unexpected FASTQ method');
if (report.metrics.some(metric => metric.quality !== 'investigational' || metric.status !== 'not_evaluated')) throw new Error('Descriptive metrics must not imply biological acceptance');
process.stdout.write(`FASTQ canonical report passed schema validation: ${report.metrics.length} metrics.\n`);
